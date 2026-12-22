//! Bounded child-process execution shared by every live runner.
//!
//! A runner never reads a pipe without a cap: a noisy or hostile target must not
//! be able to grow the server's memory. When a pipe exceeds its cap the whole
//! process tree is killed before the error is returned.

use fnscope_agent::spill;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

use super::RunLimits;

/// Runs a command with captured output, a hard deadline and per-pipe byte caps.
///
/// The caller must not remove scratch files until this returns: a timeout path waits for the
/// direct child to be reaped and signals the whole group before reporting the failure.
pub(crate) fn execute_bounded(mut command: Command, limits: &RunLimits) -> Result<Output, String> {
    configure_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start: {err}"))?;
    // Best-effort Windows commit cap; the job is closed (and the tree killed)
    // when execution returns, including every error path below.
    #[cfg(windows)]
    let _job = windows_job::Job::assign(&child, limits.max_memory_bytes);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let exceeded = Arc::new(AtomicBool::new(false));
    let (stdout_tx, stdout_rx) = mpsc::channel();
    let (stderr_tx, stderr_rx) = mpsc::channel();

    let stdout_flag = Arc::clone(&exceeded);
    let stdout_limit = limits.max_output_bytes;
    let stdout_reader = std::thread::spawn(move || {
        let _ = stdout_tx.send(read_pipe_bounded(stdout, stdout_limit, stdout_flag));
    });
    let stderr_flag = Arc::clone(&exceeded);
    let stderr_limit = limits.max_output_bytes;
    let stderr_reader = std::thread::spawn(move || {
        let _ = stderr_tx.send(read_pipe_bounded(stderr, stderr_limit, stderr_flag));
    });

    let deadline = Instant::now() + limits.timeout;
    // Poll quickly at first so short commands are noticed immediately, then
    // back off so a long build costs a handful of wakeups instead of thousands.
    let mut poll_delay = Duration::from_millis(10);
    let status = loop {
        // A reader that hit its cap stops draining; kill the tree so a blocked writer
        // cannot keep the request open, then spill whatever both pipes produced.
        if exceeded.load(Ordering::Relaxed) {
            terminate_process_tree(&mut child);
            let partial_stdout = stdout_rx
                .recv_timeout(Duration::from_millis(500))
                .unwrap_or_default();
            let partial_stderr = stderr_rx
                .recv_timeout(Duration::from_millis(500))
                .unwrap_or_default();
            let spill_path = write_partial_spill(&partial_stdout, &partial_stderr);
            return Err(output_cap_error(
                limits.max_output_bytes,
                spill_path.as_deref(),
            ));
        }

        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(err) => {
                terminate_process_tree(&mut child);
                return Err(format!("failed while waiting: {err}"));
            }
        }

        if Instant::now() >= deadline {
            terminate_process_tree(&mut child);
            // Reader threads unblock when the killed tree closes its pipe handles; they are
            // detached here so a stuck descendant cannot hold the request open.
            return Err(format!(
                "did not finish within {}s; its process tree was killed",
                limits.timeout.as_secs_f32()
            ));
        }
        // Never sleep past the deadline: the timeout branch above stays the
        // authority even when the backoff has grown beyond the remaining budget.
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(poll_delay.min(remaining));
        poll_delay = (poll_delay * 2).min(Duration::from_millis(100));
    };

    // The child exited, but a descendant may still be writing. Give the reader threads the
    // same deadline, then stop waiting so a grandchild cannot pin the request forever.
    let stdout = receive_pipe(&stdout_rx, deadline, &mut child, limits)?;
    let stderr = receive_pipe(&stderr_rx, deadline, &mut child, limits)?;
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();

    if exceeded.load(Ordering::Relaxed) {
        let spill_path = write_partial_spill(&stdout, &stderr);
        return Err(output_cap_error(
            limits.max_output_bytes,
            spill_path.as_deref(),
        ));
    }

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// One human-readable reason shared by both cap paths.
fn output_cap_error(limit: usize, spill_path: Option<&Path>) -> String {
    match spill_path {
        Some(path) => format!(
            "wrote more than {limit} bytes to stdout or stderr; its process tree was killed. \
             Partial output saved to {} (use workspace.read_file with offset/limit or \
             workspace.search_file to inspect it)",
            path.display()
        ),
        None => format!(
            "wrote more than {limit} bytes to stdout or stderr; its process tree was killed"
        ),
    }
}

/// Writes the bytes already captured from both pipes before the process tree was killed.
fn write_partial_spill(stdout: &[u8], stderr: &[u8]) -> Option<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if stdout.is_empty() && stderr.is_empty() {
        return None;
    }
    let mut text = String::new();
    if !stdout.is_empty() {
        text.push_str("=== stdout ===\n");
        text.push_str(&String::from_utf8_lossy(stdout));
        if !text.ends_with('\n') {
            text.push('\n');
        }
    }
    if !stderr.is_empty() {
        text.push_str("=== stderr ===\n");
        text.push_str(&String::from_utf8_lossy(stderr));
        if !text.ends_with('\n') {
            text.push('\n');
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = format!(
        "runner-{}-{nanos}-{}.txt",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    spill::write_file("runner", &name, &text).ok()
}

/// Receives one captured pipe before the shared deadline, killing the tree if it stalls.
fn receive_pipe(
    receiver: &mpsc::Receiver<Vec<u8>>,
    deadline: Instant,
    child: &mut Child,
    limits: &RunLimits,
) -> Result<Vec<u8>, String> {
    let now = Instant::now();
    if now < deadline {
        match receiver.recv_timeout(deadline - now) {
            Ok(data) => return Ok(data),
            Err(_) => {}
        }
    }
    terminate_process_tree(child);
    Err(format!(
        "did not close its output within {}s; its process tree was killed",
        limits.timeout.as_secs_f32()
    ))
}

/// Reads one captured pipe up to `limit` bytes, flagging the caller when it overflows.
fn read_pipe_bounded<R: Read>(pipe: Option<R>, limit: usize, exceeded: Arc<AtomicBool>) -> Vec<u8> {
    let mut buffer = Vec::new();
    let Some(mut pipe) = pipe else {
        return buffer;
    };
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                let room = limit.saturating_sub(buffer.len());
                if read > room {
                    buffer.extend_from_slice(&chunk[..room]);
                    exceeded.store(true, Ordering::Relaxed);
                    // Stop draining on purpose: the parent kills the tree as soon as it sees
                    // the flag, and a blocked writer is exactly what the timeout path handles.
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            Err(_) => break,
        }
    }
    buffer
}

/// Gives the child its own process group so a timeout can signal every descendant.
#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    command.process_group(0);
}

/// Non-Unix platforms kill the tree through the platform helper instead.
#[cfg(not(unix))]
fn configure_process_group(_command: &mut Command) {}

/// Kills the child and its descendants, then waits for the direct child to be reaped.
fn terminate_process_tree(child: &mut Child) {
    let pid = child.id();

    #[cfg(unix)]
    {
        // The leading dash targets the group created in `configure_process_group`.
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    // Even if the group helper is unavailable, stop and reap the direct child.
    let _ = child.kill();
    let _ = child.wait();

    #[cfg(unix)]
    wait_for_process_group(pid, Duration::from_secs(1));
}

/// Waits briefly for the killed group to disappear so scratch files are not removed early.
#[cfg(unix)]
fn wait_for_process_group(pid: u32, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let alive = Command::new("kill")
            .args(["-0", "--", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !alive || Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Windows Job Object carrying the memory limit.
///
/// A job is the only per-process memory cap Windows offers without a debugger.
/// It is assigned immediately after spawn, so a target can allocate a little
/// memory before the cap takes effect; the wall-clock deadline still bounds it.
#[cfg(windows)]
mod windows_job {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    type Handle = *mut c_void;

    #[repr(C)]
    struct BasicLimitInformation {
        per_process_user_time: i64,
        per_job_user_time: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct ExtendedLimitInformation {
        basic: BasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            class: u32,
            information: *mut c_void,
            length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;
    const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
    const JOB_OBJECT_LIMIT_JOB_MEMORY: u32 = 0x0000_0200;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    /// Owns the job handle; closing it kills any surviving member.
    pub(super) struct Job {
        handle: Handle,
    }

    impl Job {
        /// Creates and assigns a job, returning `None` when the OS refuses.
        pub(super) fn assign(child: &Child, memory_bytes: u64) -> Option<Self> {
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let limit = memory_bytes as usize;
                let mut information = ExtendedLimitInformation {
                    basic: BasicLimitInformation {
                        per_process_user_time: 0,
                        per_job_user_time: 0,
                        limit_flags: JOB_OBJECT_LIMIT_PROCESS_MEMORY
                            | JOB_OBJECT_LIMIT_JOB_MEMORY
                            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                        minimum_working_set_size: 0,
                        maximum_working_set_size: 0,
                        active_process_limit: 0,
                        affinity: 0,
                        priority_class: 0,
                        scheduling_class: 0,
                    },
                    io_info: IoCounters {
                        read_operation_count: 0,
                        write_operation_count: 0,
                        other_operation_count: 0,
                        read_transfer_count: 0,
                        write_transfer_count: 0,
                        other_transfer_count: 0,
                    },
                    process_memory_limit: limit,
                    job_memory_limit: limit,
                    peak_process_memory_used: 0,
                    peak_job_memory_used: 0,
                };
                let configured = SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                    &mut information as *mut ExtendedLimitInformation as *mut c_void,
                    size_of::<ExtendedLimitInformation>() as u32,
                );
                let assigned = configured != 0
                    && AssignProcessToJobObject(handle, child.as_raw_handle() as Handle) != 0;
                if !assigned {
                    let _ = CloseHandle(handle);
                    return None;
                }
                Some(Self { handle })
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_cap_spills_partial_stdout_before_killing_the_tree() {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args([
                "/C",
                "for /L %i in (1,1,500) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            ]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args([
                "-c",
                "i=0; while [ $i -lt 500 ]; do printf 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\\n'; i=$((i+1)); done",
            ]);
            command
        };
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let limits = RunLimits {
            timeout: Duration::from_secs(10),
            max_output_bytes: 256,
            max_memory_bytes: 64 * 1024 * 1024,
        };
        let error = execute_bounded(command, &limits).expect_err("cap should kill the process");
        assert!(error.contains("Partial output saved to"), "{error}");
        let path = error
            .split("Partial output saved to ")
            .nth(1)
            .and_then(|rest| rest.split(" (use workspace").next())
            .expect("spill path in error");
        let spilled = std::fs::read_to_string(path).expect("spill file");
        assert!(spilled.contains("=== stdout ==="), "{spilled}");
        assert!(spilled.contains("xxxx"));
        assert!(spilled.len() >= 200);
        let _ = std::fs::remove_file(path);
        if let Some(parent) = Path::new(path).parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }

    #[test]
    fn timeout_bounds_the_wait_and_kills_the_tree() {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "ping -n 30 127.0.0.1 > NUL"]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 30"]);
            command
        };
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let limits = RunLimits {
            timeout: Duration::from_millis(150),
            max_output_bytes: 1024,
            max_memory_bytes: 64 * 1024 * 1024,
        };
        let started = Instant::now();
        let error = execute_bounded(command, &limits).expect_err("timeout should kill the process");
        assert!(error.contains("did not finish within"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "timeout did not bound the wait: {:?}",
            started.elapsed()
        );
    }
}
