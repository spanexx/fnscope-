//! Server-owned explicit close for a shared PTY terminal session.

use crate::terminal::SessionRegistry;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::{json, Value};
use std::sync::Arc;

/// Closes one terminal session, killing its process tree and freeing a slot.
pub struct TerminalCloseTool {
    terminal: Arc<SessionRegistry>,
}

impl TerminalCloseTool {
    /// Builds the close tool over the shared PTY session registry.
    pub fn new(terminal: Arc<SessionRegistry>) -> Self {
        Self { terminal }
    }
}

impl Tool for TerminalCloseTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "terminal.close",
            "Close one terminal session by id, killing its process tree and freeing a session slot.",
            &[("sessionId", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = call
            .args
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return ToolResult::failed("sessionId is required");
        };
        let Some(session) = self.terminal.get(session_id) else {
            return ToolResult::failed(format!("unknown terminal session: {session_id}"));
        };
        let view = session.view();
        if !self.terminal.remove(session_id) {
            return ToolResult::failed(format!("unknown terminal session: {session_id}"));
        }
        ToolResult::done(
            format!("closed shell {session_id}"),
            json!({
                "ok": true,
                "sessionId": session_id,
                "closed": true,
                "owner": view.owner,
                "status": view.status,
            }),
        )
    }
}

#[cfg(test)]
#[path = "terminal_close_tests.rs"]
mod tests;
