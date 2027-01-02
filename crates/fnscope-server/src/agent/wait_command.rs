//! Bounded command waits: timeout, capped output and process-tree cleanup.

use std::process::Stdio;
use std::time::Duration;

use fnscope_store::SessionWaitRecord;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

const WAIT_COMMAND_DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const WAIT_COMMAND_MAX_TIMEOUT: Duration = Duration::from_secs(300);
const WAIT_OUTPUT_BYTE_LIMIT: usize = 16 * 1024;
const WAIT_OUTPUT_CHAR_LIMIT: usize = 2000;

fn command_timeout(predicate: &Value) -> Duration {
    let millis = predicate
        .get("timeoutMilliseconds")
        .and_then(Value::as_f64)
        .or_else(|| {
            predicate
                .get("timeoutSeconds")
                .and_then(Value::as_f64)
                .map(|seconds| seconds * 1000.0)
        });
    match millis {
        Some(value) if value.is_finite() && value > 0.0 => Duration::from_millis(
            (value as u64).clamp(10, WAIT_COMMAND_MAX_TIMEOUT.as_millis() as u64),
        ),
        Some(_) => Duration::from_millis(10),
        None => WAIT_COMMAND_DEFAULT_TIMEOUT,
    }
}

async fn read_bounded<R>(mut reader: R, limit: usize) -> (Vec<u8>, bool)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut output = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut truncated = false;
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if output.len() < limit {
                    let take = (limit - output.len()).min(read);
                    output.extend_from_slice(&buffer[..take]);
                    if take < read {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
        }
    }
    (output, truncated)
}

fn clip_output(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .take(WAIT_OUTPUT_CHAR_LIMIT)
        .collect()
}

/// Owns a wait command process and kills its whole process tree on cancel/drop.
struct WaitChild {
    child: Option<tokio::process::Child>,
    pid: Option<u32>,
}

impl WaitChild {
    fn new(child: tokio::process::Child) -> Self {
        let pid = child.id();
        Self {
            child: Some(child),
            pid,
        }
    }
}

impl Drop for WaitChild {
    fn drop(&mut self) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        if let Some(pid) = self.pid {
            #[cfg(unix)]
            unsafe {
                // Negative pid targets the process group created by `wait_command`.
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
        let _ = child.start_kill();
    }
}

pub(super) async fn wait_command(_wait: &SessionWaitRecord, predicate: &Value) -> Option<Value> {
    let command = predicate.get("command").and_then(Value::as_str)?.trim();
    if command.is_empty() {
        return None;
    }
    let cwd = predicate.get("cwd").and_then(Value::as_str);
    let mut process = if cfg!(windows) {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    } else {
        let mut cmd = tokio::process::Command::new("sh");
        cmd.args(["-lc", command]);
        cmd
    };
    if let Some(cwd) = cwd {
        process.current_dir(cwd);
    }
    #[cfg(unix)]
    {
        process.process_group(0);
    }
    process
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let timeout = command_timeout(predicate);
    let mut child = WaitChild::new(process.spawn().ok()?);
    let stdout = child.child.as_mut()?.stdout.take()?;
    let stderr = child.child.as_mut()?.stderr.take()?;
    let limit = WAIT_OUTPUT_BYTE_LIMIT;
    let outcome = tokio::time::timeout(timeout, async move {
        let (status, stdout, stderr) = {
            let child_process = child.child.as_mut().expect("spawned wait child");
            tokio::join!(
                child_process.wait(),
                read_bounded(stdout, limit),
                read_bounded(stderr, limit),
            )
        };
        (status, stdout, stderr)
    })
    .await;
    match outcome {
        Ok((Ok(status), (out, out_trunc), (err, err_trunc))) => {
            let stdout_text = clip_output(&out);
            let stderr_text = clip_output(&err);
            Some(json!({
                "kind": "command",
                "exitCode": status.code(),
                "stdout": stdout_text,
                "stderr": stderr_text,
                "stdoutTruncated": out_trunc
                    || stdout_text.chars().count() >= WAIT_OUTPUT_CHAR_LIMIT,
                "stderrTruncated": err_trunc
                    || stderr_text.chars().count() >= WAIT_OUTPUT_CHAR_LIMIT,
                "timedOut": false,
            }))
        }
        Ok(_) => Some(json!({
            "kind": "command",
            "error": "command could not be run",
            "timedOut": false
        })),
        Err(_) => Some(json!({
            "kind": "command",
            "error": format!("command timed out after {} ms", timeout.as_millis()),
            "timedOut": true
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command_wait() -> SessionWaitRecord {
        SessionWaitRecord {
            id: "wat_cmd".to_owned(),
            project_scope_id: ".".to_owned(),
            assistant_session_id: "as".to_owned(),
            owner_key: "main".to_owned(),
            turn_id: "trn".to_owned(),
            wait_kind: "command".to_owned(),
            predicate_json: "{}".to_owned(),
            status: "waiting".to_owned(),
            wake_payload_json: None,
            due_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[tokio::test]
    async fn command_wait_is_bounded_and_reports_output() {
        let wait = command_wait();
        let fired = wait_command(&wait, &json!({ "command": "echo wait-ok" }))
            .await
            .expect("command payload");
        assert_eq!(fired["timedOut"], false, "{fired}");
        assert!(fired["stdout"]
            .as_str()
            .is_some_and(|stdout| stdout.contains("wait-ok")));

        let slow = if cfg!(windows) {
            "ping -n 6 127.0.0.1 > nul"
        } else {
            "sleep 5"
        };
        let started = std::time::Instant::now();
        let timed_out = wait_command(&wait, &json!({ "command": slow, "timeoutSeconds": 0.1 }))
            .await
            .expect("timeout payload");
        assert_eq!(timed_out["timedOut"], true, "{timed_out}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn read_bounded_truncates_large_output() {
        let (mut writer, reader) = tokio::io::duplex(4096);
        let producer = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let _ = writer.write_all(&vec![b'x'; 100]).await;
        });
        let (bytes, truncated) = read_bounded(reader, 10).await;
        assert_eq!(bytes.len(), 10);
        assert!(truncated);
        producer.await.expect("producer");
    }
}
