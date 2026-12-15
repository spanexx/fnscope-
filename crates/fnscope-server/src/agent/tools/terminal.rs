//! Server-owned shell execution for `terminal.run`.
//!
//! The command runs in the shared PTY registry, so the assistant panel and the
//! terminal dock show the same shell id and output. The permission gate decides
//! whether a command may start.

use crate::terminal::session::{CreateRequest, SessionStatus};
use crate::terminal::SessionRegistry;
use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest a terminal command may run when the call omits `timeoutMs`.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// Poll interval while the PTY runs.
const POLL: Duration = Duration::from_millis(25);
/// Cleaned command output kept inline before it is spilled to a temp file.
const MAX_INLINE_OUTPUT_CHARS: usize = 16_000;
/// Head and tail previews embedded with a spilled terminal observation.
const TERMINAL_HEAD_PREVIEW_CHARS: usize = 4_000;
const TERMINAL_TAIL_PREVIEW_CHARS: usize = 2_000;

/// Runs one shell command in a visible agent PTY session.
pub struct TerminalRunTool {
    root: PathBuf,
    terminal: Arc<SessionRegistry>,
    scope_id: Option<String>,
}

impl TerminalRunTool {
    /// Builds the tool for one project root and the shared shell registry.
    pub fn new(root: impl Into<PathBuf>, terminal: Arc<SessionRegistry>) -> Self {
        Self {
            root: root.into(),
            terminal,
            scope_id: None,
        }
    }

    /// Places oversized command output under `<temp_dir>/fnscope-spill/<scope_id>/`.
    pub fn with_scope(mut self, scope_id: impl Into<String>) -> Self {
        self.scope_id = Some(scope_id.into());
        self
    }

    /// Builds the output fields, spilling the complete cleaned output when oversized.
    fn output_fields(&self, session_id: &str, full_output: &str) -> Value {
        let total_lines = spill::total_lines(full_output);
        if full_output.chars().count() <= MAX_INLINE_OUTPUT_CHARS {
            return json!({
                "output": full_output,
                "totalLines": total_lines,
            });
        }
        let scope = self.scope_id.as_deref().unwrap_or("terminal");
        let file_name = format!("term-{}.txt", spill::sanitize_component(session_id));
        let spill_path = spill::write_file(scope, &file_name, full_output)
            .ok()
            .map(|path| path.to_string_lossy().into_owned());
        let head = spill::head_preview(full_output, TERMINAL_HEAD_PREVIEW_CHARS);
        let tail = spill::tail_preview(full_output, TERMINAL_TAIL_PREVIEW_CHARS);
        let notice = spill_path
            .clone()
            .unwrap_or_else(|| "spill file unavailable".to_owned());
        let mut fields = json!({
            "output": format!("{head}\n… ({total_lines} lines total; full output saved to {notice}) …\n{tail}"),
            "totalLines": total_lines,
            "headPreview": head,
            "tailPreview": tail,
        });
        if let Some(path) = spill_path {
            fields["spillPath"] = json!(path);
        }
        fields
    }

    /// Adds the output fields to the shared shell metadata payload.
    fn command_data(&self, session_id: &str, command: &str, full_output: &str) -> Value {
        let mut data = json!({
            "shellId": session_id,
            "command": command,
        });
        if let (Some(target), Some(fields)) = (
            data.as_object_mut(),
            self.output_fields(session_id, full_output)
                .as_object()
                .cloned(),
        ) {
            for (key, value) in fields {
                target.insert(key, value);
            }
        }
        data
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
                let full_output = session.output();
                let mut data = self.command_data(&view.id, command_text, &full_output);
                if let Some(object) = data.as_object_mut() {
                    object.insert("exitCode".to_owned(), Value::Null);
                    object.insert("timedOut".to_owned(), json!(true));
                }
                return ToolResult::done(
                    format!("`{command_text}` timed out after {}s", timeout.as_secs()),
                    data,
                );
            }
            std::thread::sleep(POLL);
        }
        let full_output = session.output();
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
        let mut data = self.command_data(&view.id, command_text, &full_output);
        if let Some(object) = data.as_object_mut() {
            object.insert("exitCode".to_owned(), json!(exit_code));
            object.insert("durationMs".to_owned(), json!(duration_ms));
            object.insert("ok".to_owned(), json!(exit_code == 0));
        }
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
            // Cold ConPTY + PowerShell start can exceed a 5 s budget; the product
            // default is 60 s and the failure should still be observed as exit 3.
            args: json!({ "command": command, "timeoutMs": 30000 }),
        });
        assert!(!result.ok, "{}", result.summary);
        assert_eq!(result.data["exitCode"], 3);
        assert!(result.data["output"]
            .as_str()
            .unwrap_or_default()
            .contains("broken"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn oversized_shell_output_spills_the_complete_cleaned_text() {
        let root = root();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let scope = format!("term-test-{stamp}");
        let tool = tool(&root).with_scope(scope.clone());
        let full = format!("HEAD-MARKER\n{}\nTAIL-MARKER", "line\n".repeat(5_000));
        let fields = tool.output_fields("term-xyz", &full);
        let spill_path = fields["spillPath"].as_str().expect("spill path");
        assert_eq!(std::fs::read_to_string(spill_path).expect("spill"), full);
        assert_eq!(
            fields["totalLines"].as_u64().unwrap_or_default(),
            spill::total_lines(&full) as u64
        );
        assert!(fields["headPreview"]
            .as_str()
            .unwrap_or_default()
            .starts_with("HEAD-MARKER"));
        assert!(fields["tailPreview"]
            .as_str()
            .unwrap_or_default()
            .ends_with("TAIL-MARKER"));
        assert!(
            fields["output"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .count()
                < full.chars().count()
        );
        let _ = spill::remove_scope_dir(&scope);
        let _ = std::fs::remove_dir_all(root);
    }
}
