//! Frontend-owned tools executed through the UI bridge.
//!
//! `app.*`, `ui.*`, terminal panel verbs and the blueprint fix action all use the
//! same typed handler. The browser applies the command and acknowledges with its
//! refreshed snapshot; the handler turns that into one observation.

use crate::agent::ui_bridge::{BridgeError, UiBridgeTransport, UiCommand, ACK_TIMEOUT};
use fnscope_agent::{ToolCall, ToolHandler, ToolResult, ToolSpec};
use serde_json::json;
use std::sync::Arc;

/// One executable frontend command.
pub struct UiTool {
    spec: ToolSpec,
    bridge: Arc<dyn UiBridgeTransport>,
}

impl UiTool {
    /// Build one command tool from its authoritative catalog spec.
    pub fn new(spec: ToolSpec, bridge: Arc<dyn UiBridgeTransport>) -> Self {
        Self { spec, bridge }
    }
}

impl ToolHandler for UiTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let command = UiCommand::new(self.spec.name.clone(), call.args.clone());
        let outcome = pollster::block_on(self.bridge.execute(command, ACK_TIMEOUT));
        match outcome {
            Ok(result) if result.ok => ToolResult::done(
                format!("{} acknowledged", self.spec.name),
                json!({
                    "ok": true,
                    "commandId": result.command_id,
                    "action": result.action,
                    "params": result.params,
                    "snapshot": result.snapshot,
                }),
            ),
            Ok(result) => {
                let kind = if result.timed_out {
                    "bridge_timeout"
                } else {
                    "bridge_error"
                };
                let message = result
                    .error
                    .unwrap_or_else(|| "the browser did not acknowledge the UI command".to_owned());
                ToolResult::failed_with(
                    message.clone(),
                    json!({
                        "ok": false,
                        "commandId": result.command_id,
                        "action": result.action,
                        "params": result.params,
                        "timedOut": result.timed_out,
                        "errorKind": kind,
                        "error": message,
                    }),
                )
            }
            Err(BridgeError::Transport(error)) => ToolResult::failed_with(
                error.clone(),
                json!({
                    "ok": false,
                    "action": self.spec.name,
                    "errorKind": "bridge_error",
                    "error": error,
                }),
            ),
        }
    }
}

/// Names whose effect belongs to the browser, not the Rust workspace.
pub const FRONTEND_TOOLS: [&str; 18] = [
    "app.navigate",
    "app.focus",
    "app.openPanel",
    "app.highlight",
    "app.selectNode",
    "app.setInvokeMode",
    "ui.switchView",
    "ui.selectBlock",
    "ui.focusBlock",
    "ui.openDrawer",
    "ui.closeDrawer",
    "ui.toggleTerminal",
    "ui.captureViewport",
    "ui.newProject",
    "workspace.applyFix",
    "terminal.send",
    "terminal.read",
    "terminal.open",
];

/// Build one handler per frontend-owned catalog spec.
pub fn frontend_tools(bridge: Arc<dyn UiBridgeTransport>, specs: &[ToolSpec]) -> Vec<UiTool> {
    specs
        .iter()
        .filter(|spec| FRONTEND_TOOLS.contains(&spec.name.as_str()))
        .cloned()
        .map(|spec| UiTool::new(spec, Arc::clone(&bridge)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ui_bridge::{BridgeError, UiCommandResult};
    use serde_json::Value;
    use std::sync::Mutex;
    use std::time::Duration;

    struct TimeoutBridge {
        seen_timeout: Mutex<Option<Duration>>,
    }

    #[async_trait::async_trait]
    impl UiBridgeTransport for TimeoutBridge {
        async fn execute(
            &self,
            command: UiCommand,
            timeout: Duration,
        ) -> Result<UiCommandResult, BridgeError> {
            *self.seen_timeout.lock().expect("timeout") = Some(timeout);
            Ok(UiCommandResult {
                ok: false,
                command_id: "cmd-timeout".to_owned(),
                action: command.action,
                params: command.params,
                snapshot: Value::Null,
                timed_out: true,
                error: Some("timed out".to_owned()),
            })
        }
    }

    #[test]
    fn a_bridge_timeout_becomes_a_typed_failure_observation() {
        let bridge = Arc::new(TimeoutBridge {
            seen_timeout: Mutex::new(None),
        });
        let spec = ToolSpec::object("ui.selectBlock", "Select", &[("kind", "string", true)]);
        let tool = UiTool::new(spec, bridge.clone());
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "ui.selectBlock".to_owned(),
            args: json!({ "kind": "schema", "id": "Order" }),
        });
        assert!(!result.ok);
        assert_eq!(result.summary, "timed out");
        assert_eq!(result.data["errorKind"], "bridge_timeout");
        assert_eq!(result.data["timedOut"], true);
        assert_eq!(
            *bridge.seen_timeout.lock().expect("timeout"),
            Some(ACK_TIMEOUT)
        );
        assert_eq!(ACK_TIMEOUT, Duration::from_secs(6));
    }
}
