//! Server-owned shell execution for `terminal.run`.
//!
//! Commands run in the project root with the same bounded process limits as the
//! invoke runners. The permission gate decides whether a command may start.

use crate::runner::RunLimits;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Longest a terminal command may run when the call omits `timeoutMs`.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// Most stdout/stderr characters kept for the model and the drawer.
const MAX_OUTPUT_CHARS: usize = 12_000;

/// Runs one shell command inside the project root.
pub struct TerminalRunTool {
    root: PathBuf,
}

impl TerminalRunTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Tool for TerminalRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "terminal.run",
            "Run one shell command in the project root. Approval-gated; returns stdout, stderr and the exit code.",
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
        let mut command = shell_command(command_text);
        command.current_dir(&self.root);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let started = std::time::Instant::now();
        let output = match crate::runner::execute_bounded(
            command,
            &RunLimits {
                timeout,
                ..Default::default()
            },
        ) {
            Ok(output) => output,
            Err(error) => return ToolResult::failed(format!("could not start the shell: {error}")),
        };
        let stdout = clip(&String::from_utf8_lossy(&output.stdout));
        let stderr = clip(&String::from_utf8_lossy(&output.stderr));
        let exit_code = output.status.code().unwrap_or(-1);
        let duration_ms = started.elapsed().as_millis() as u64;
        let summary = if output.status.success() {
            format!("`{command_text}` exited 0 in {duration_ms}ms")
        } else {
            format!("`{command_text}` exited {exit_code} in {duration_ms}ms")
        };
        let data = json!({
            "command": command_text,
            "exitCode": exit_code,
            "stdout": stdout,
            "stderr": stderr,
            "durationMs": duration_ms,
            "ok": output.status.success(),
        });
        if output.status.success() {
            ToolResult::done(summary, data)
        } else {
            ToolResult::failed_with(summary, data)
        }
    }
}

/// Platform shell wrapper for one command line.
fn shell_command(command_text: &str) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        command.args(["/C", command_text]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.args(["-c", command_text]);
        command
    }
}

/// Keeps a drawer-sized preview without splitting a UTF-8 boundary.
fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_OUTPUT_CHARS {
        return text.to_owned();
    }
    text.chars().take(MAX_OUTPUT_CHARS).collect::<String>() + "…"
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

    #[test]
    fn a_successful_command_returns_stdout_and_exit_zero() {
        let root = root();
        let tool = TerminalRunTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            args: json!({ "command": "echo fnscope-shell" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["exitCode"], 0);
        assert!(result.data["stdout"]
            .as_str()
            .unwrap_or_default()
            .contains("fnscope-shell"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_failing_command_keeps_output_for_the_model() {
        let root = root();
        let tool = TerminalRunTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            args: json!({ "command": "echo broken >&2; exit 3" }),
        });
        assert!(!result.ok);
        assert_eq!(result.data["exitCode"], 3);
        assert!(result.data["stderr"]
            .as_str()
            .unwrap_or_default()
            .contains("broken"));
        let _ = std::fs::remove_dir_all(root);
    }
}
