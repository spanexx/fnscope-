//! Server-owned shell execution for `terminal.run`.
//!
//! Commands run in the shared PTY registry, so the assistant panel and the
//! terminal dock show the same shell id and output. The permission gate decides
//! whether a command may start.

use crate::terminal::session::{CreateRequest, Session, SessionStatus};
use crate::terminal::SessionRegistry;
use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest a terminal command may run when the call omits `timeoutMs`.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// Poll interval while the PTY runs.
const POLL: Duration = Duration::from_millis(25);
/// How long a background start waits for early output/exit before returning.
const BACKGROUND_SETTLE: Duration = Duration::from_millis(350);
/// Quiet window after writing into an existing session before reading its tail.
const TARGET_QUIET_WINDOW: Duration = Duration::from_millis(400);
/// Short UI grace before an exited one-off agent command session is reaped.
const RESULT_RETIRE_GRACE: Duration = Duration::from_millis(1_200);
/// Lines returned in the session-aware `tail` field.
const TERMINAL_TAIL_LINES: usize = 25;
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
    store: Option<Arc<Store>>,
}

impl TerminalRunTool {
    /// Builds the tool for one project root and the shared shell registry.
    pub fn new(root: impl Into<PathBuf>, terminal: Arc<SessionRegistry>) -> Self {
        Self {
            root: root.into(),
            terminal,
            scope_id: None,
            store: None,
        }
    }

    /// Places oversized command output under `<temp_dir>/fnscope-spill/<scope_id>/`.
    pub fn with_scope(mut self, scope_id: impl Into<String>) -> Self {
        self.scope_id = Some(scope_id.into());
        self
    }

    /// Enables the best-effort `last_test_pass` work receipt.
    pub fn with_store(mut self, store: Arc<Store>) -> Self {
        self.store = Some(store);
        self
    }

    /// Records a passing test-like command for the clock ledger.
    fn record_pass(&self, command: &str, shell_id: &str, exit_code: Option<i32>) {
        if exit_code != Some(0) {
            return;
        }
        if let Some(store) = self.store.as_ref() {
            crate::agent::clock_hooks::record_test_pass(store, &self.root, command, shell_id);
        }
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

    /// Shared result payload for an existing or newly created session.
    fn session_data(
        &self,
        session_id: &str,
        command: &str,
        session: &Session,
        status: &str,
        full_output: &str,
    ) -> Value {
        let mut data = self.command_data(session_id, command, full_output);
        if let Some(object) = data.as_object_mut() {
            object.insert("sessionId".to_owned(), json!(session_id));
            object.insert("status".to_owned(), json!(status));
            object.insert("tail".to_owned(), json!(session.tail(TERMINAL_TAIL_LINES)));
            object.insert("exitCode".to_owned(), json!(session.exit_code()));
        }
        data
    }

    /// Resolves an optional cwd against the project root; default is the root.
    fn resolve_cwd(&self, value: Option<&Value>) -> PathBuf {
        let Some(raw) = value
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
        else {
            return self.root.clone();
        };
        let path = Path::new(raw);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        }
    }

    /// Writes into an existing session so cwd and environment persist.
    fn run_in_session(&self, target: &str, command_text: &str) -> ToolResult {
        let Some(session) = self.terminal.get(target) else {
            return ToolResult::failed(format!("unknown terminal session: {target}"));
        };
        if session.status() == SessionStatus::Exited {
            return ToolResult::failed(format!(
                "terminal session {target} has exited; omit sessionId to start a new command"
            ));
        }
        if let Err(error) = session.write(&format!("{command_text}\r")) {
            return ToolResult::failed(format!(
                "could not write to terminal session {target}: {error}"
            ));
        }
        let started = Instant::now();
        while started.elapsed() < TARGET_QUIET_WINDOW && session.status() != SessionStatus::Exited {
            std::thread::sleep(POLL);
        }
        let full_output = session.output();
        let exit_code = session.exit_code();
        let status = session_status_word(session.status());
        let mut data = self.session_data(target, command_text, &session, status, &full_output);
        if let Some(object) = data.as_object_mut() {
            let duration_ms = started.elapsed().as_millis() as u64;
            object.insert("durationMs".to_owned(), json!(duration_ms));
            object.insert("timedOut".to_owned(), json!(false));
            object.insert(
                "ok".to_owned(),
                json!(exit_code.is_none_or(|code| code == 0)),
            );
            if let Some(code) = exit_code {
                object.insert(
                    "digest".to_owned(),
                    json!(session.digest(command_text, code, duration_ms)),
                );
            }
        }
        let summary = match exit_code {
            Some(code) => format!("shell {target} finished `{command_text}` with exit {code}"),
            None => format!("wrote `{command_text}` to shell {target}"),
        };
        self.record_pass(command_text, target, exit_code);
        if exit_code.is_some_and(|code| code != 0) {
            ToolResult::failed_with(summary, data)
        } else {
            ToolResult::done(summary, data)
        }
    }

    /// Starts a long-running command in a visible session and returns at once.
    fn start_background(
        &self,
        session_id: &str,
        session: &Session,
        command_text: &str,
        started: Instant,
    ) -> ToolResult {
        while started.elapsed() < BACKGROUND_SETTLE && session.status() != SessionStatus::Exited {
            std::thread::sleep(POLL);
        }
        let full_output = session.output();
        let exit_code = session.exit_code();
        let status = session_status_word(session.status());
        let duration_ms = started.elapsed().as_millis() as u64;
        let mut data = self.session_data(session_id, command_text, session, status, &full_output);
        if let Some(object) = data.as_object_mut() {
            object.insert("background".to_owned(), json!(true));
            object.insert("durationMs".to_owned(), json!(duration_ms));
            object.insert("timedOut".to_owned(), json!(false));
            object.insert(
                "ok".to_owned(),
                json!(exit_code.is_none_or(|code| code == 0)),
            );
            if let Some(code) = exit_code {
                object.insert(
                    "digest".to_owned(),
                    json!(session.digest(command_text, code, duration_ms)),
                );
            }
        }
        self.record_pass(command_text, session_id, exit_code);
        match exit_code {
            Some(code) if code != 0 => ToolResult::failed_with(
                format!("shell {session_id} exited {code} for `{command_text}` in {duration_ms}ms"),
                data,
            ),
            Some(code) => ToolResult::done(
                format!(
                    "shell {session_id} finished `{command_text}` in {duration_ms}ms (exit {code})"
                ),
                data,
            ),
            None => ToolResult::done(
                format!("shell {session_id} is running `{command_text}` in the background"),
                data,
            ),
        }
    }
}

/// Maps a PTY status to the section 27 result status text.
fn session_status_word(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Exited => "done",
        SessionStatus::AwaitingInput => "awaiting_input",
        SessionStatus::Idle | SessionStatus::Running => "running",
    }
}

/// Bounded prompt heuristic for a still-running command tail.
fn prompt_status(tail: &str) -> &'static str {
    let lower = tail.to_ascii_lowercase();
    let prompt = ["password", "continue", "[y/n]", "(y/n)", "press any key"]
        .iter()
        .any(|needle| lower.contains(needle))
        || tail.trim_end().ends_with('>');
    if prompt {
        "awaiting_input"
    } else {
        "running"
    }
}

impl Tool for TerminalRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "terminal.run",
            "Run one shell command in a visible shared terminal. Reuse sessionId to keep cwd/env, set background:true for long-running servers or watchers, or omit sessionId for a fresh command session. Approval-gated; returns shellId, status, output/tail and exit code.",
            &[
                ("command", "string", true),
                ("sessionId", "string", false),
                ("timeoutMs", "number", false),
                ("background", "boolean", false),
                ("cwd", "string", false),
            ],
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
        if let Some(target) = call
            .args
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return self.run_in_session(target, command_text);
        }
        let timeout = call
            .args
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .filter(|millis| *millis > 0)
            .map(Duration::from_millis)
            .unwrap_or(DEFAULT_TIMEOUT)
            .min(Duration::from_secs(300));
        let background = call
            .args
            .get("background")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cwd = self.resolve_cwd(call.args.get("cwd"));
        let title = format!(
            "agent: {}",
            command_text.chars().take(50).collect::<String>()
        );
        let view = match self.terminal.create(CreateRequest {
            owner: "agent".to_owned(),
            title: Some(title),
            command: Some(command_text.to_owned()),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            scope_id: None,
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
        session.set_retire_grace(RESULT_RETIRE_GRACE);
        let started = Instant::now();
        if background {
            return self.start_background(&view.id, &session, command_text, started);
        }
        while session.status() != SessionStatus::Exited {
            if started.elapsed() >= timeout {
                let full_output = session.output();
                let tail = session.tail(TERMINAL_TAIL_LINES);
                let status = prompt_status(&tail);
                let mut data =
                    self.session_data(&view.id, command_text, &session, status, &full_output);
                if let Some(object) = data.as_object_mut() {
                    object.insert("timedOut".to_owned(), json!(true));
                    object.insert("ok".to_owned(), json!(false));
                    object.insert(
                        "durationMs".to_owned(),
                        json!(started.elapsed().as_millis() as u64),
                    );
                }
                return ToolResult::done(
                    format!(
                        "`{command_text}` is still running after {}s in shell {} ({status})",
                        timeout.as_secs(),
                        view.id
                    ),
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
        let mut data = self.session_data(&view.id, command_text, &session, "done", &full_output);
        if let Some(object) = data.as_object_mut() {
            object.insert("exitCode".to_owned(), json!(exit_code));
            object.insert("durationMs".to_owned(), json!(duration_ms));
            object.insert("ok".to_owned(), json!(exit_code == 0));
            object.insert(
                "digest".to_owned(),
                json!(session.digest(command_text, exit_code, duration_ms)),
            );
        }
        self.record_pass(command_text, &view.id, Some(exit_code));
        if exit_code == 0 {
            ToolResult::done(summary, data)
        } else {
            ToolResult::failed_with(summary, data)
        }
    }
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod tests;
