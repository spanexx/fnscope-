//! Server-owned shell execution for `terminal.run`.
//!
//! The command runs in the shared PTY registry, so the assistant panel and the
//! terminal dock show the same shell id and output. The permission gate decides
//! whether a command may start.

use crate::terminal::session::{CreateRequest, SessionStatus};
use crate::terminal::SessionRegistry;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest a terminal command may run when the call omits `timeoutMs`.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// Poll interval while the PTY runs.
const POLL: Duration = Duration::from_millis(25);
/// Lines kept from the shell buffer.
const TAIL_LINES: usize = 400;

/// Runs one shell command in a visible agent PTY session.
pub struct TerminalRunTool {
    root: PathBuf,
    terminal: Arc<SessionRegistry>,
}

impl TerminalRunTool {
    /// Builds the tool for one project root and the shared shell registry.
    pub fn new(root: impl Into<PathBuf>, terminal: Arc<SessionRegistry>) -> Self {
        Self {
            root: root.into(),
            terminal,
        }
    }
}

impl Tool for TerminalRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "terminal.run",
            "Run one shell command in a visible agent shell. Approval-gated; returns the shell id, output and exit code.",
            &[("command", "string", true), ("timeoutMs", "number", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let command_text = call
            .args
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if command_text.is_empty() {
            return ToolResult::failed("command is required");
        }
        let timeout = call
            .args
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .filter(|millis| *millis > 0)
            .map(Duration::from_millis)
            .unwrap_or(DEFAULT_TIMEOUT)
            .min(Duration::from_secs(300));
        let title = format!(
            "agent: {}",
            command_text.chars().take(50).collect::<String>()
        );
        let view = match self.terminal.create(CreateRequest {
            owner: "agent".to_owned(),
            title: Some(title),
            command: Some(command_text.to_owned()),
            cwd: Some(self.root.to_string_lossy().into_owned()),
            rows: Some(40),
            cols: Some(120),
        }) {
            Ok(view) => view,
            Err(error) => {
                return ToolResult::failed(format!("could not open an agent shell: {error}"))
            }
        };
        let Some(session) = self.terminal.get(&view.id) else {
            return ToolResult::failed("the agent shell disappeared after it was created");
        };
        let started = Instant::now();
        while session.status() != SessionStatus::Exited {
            if started.elapsed() >= timeout {
                return ToolResult::done(
                    format!("`{command_text}` timed out after {}s", timeout.as_secs()),
                    json!({
                        "shellId": view.id,
                        "command": command_text,
                        "output": session.tail(TAIL_LINES),
                        "exitCode": Value::Null,
                        "timedOut": true,
                    }),
                );
            }
            std::thread::sleep(POLL);
        }
        let output = session.tail(TAIL_LINES);
        let exit_code = session.exit_code().unwrap_or(-1);
        let duration_ms = started.elapsed().as_millis() as u64;
        let summary = if exit_code == 0 {
            format!(
                "shell {} finished `{command_text}` in {duration_ms}ms",
                view.id
            )
        } else {
            format!(
                "shell {} exited {exit_code} for `{command_text}` in {duration_ms}ms",
                view.id
            )
        };
        let data = json!({
            "shellId": view.id,
            "command": command_text,
            "output": output,
            "exitCode": exit_code,
            "durationMs": duration_ms,
            "ok": exit_code == 0,
        });
        if exit_code == 0 {
            ToolResult::done(summary, data)
        } else {
            ToolResult::failed_with(summary, data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fnscope-terminal-{stamp}"));
        std::fs::create_dir_all(&path).expect("root");
        path
    }

    fn tool(root: &PathBuf) -> TerminalRunTool {
        TerminalRunTool::new(root.clone(), Arc::new(SessionRegistry::new()))
    }

    #[test]
    fn a_successful_command_returns_a_shell_id_and_output() {
        let root = root();
        let result = tool(&root).execute(&ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            // ConPTY plus a cold PowerShell start on a loaded CI runner can spend
            // several seconds before the command even runs; the product default is
            // 60 s, so the test must not use a 5 s budget.
            args: json!({ "command": "echo fnscope-shell", "timeoutMs": 30000 }),
        });
        assert!(result.ok, "{}", result.summary);
        assert!(result.data["shellId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()));
        assert!(result.data["output"]
            .as_str()
            .unwrap_or_default()
            .contains("fnscope-shell"));
        assert_eq!(result.data["exitCode"], 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_failing_command_keeps_output_and_exit_code() {
        let root = root();
        // PowerShell has no `>&2`; write to the error stream explicitly.
        let command = if cfg!(windows) {
            "[Console]::Error.WriteLine('broken'); exit 3"
        } else {
            "echo broken >&2; exit 3"
        };
        let result = tool(&root).execute(&ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            args: json!({ "command": command, "timeoutMs": 5000 }),
        });
        assert!(!result.ok);
        assert_eq!(result.data["exitCode"], 3);
        assert!(result.data["output"]
            .as_str()
            .unwrap_or_default()
            .contains("broken"));
        let _ = std::fs::remove_dir_all(root);
    }
}
