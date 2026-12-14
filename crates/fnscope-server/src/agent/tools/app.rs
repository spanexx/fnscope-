//! Server-routed `app.*` UI commands.
//!
//! Each tool emits one `UiCommand` over the live stream, waits for the browser's
//! ack and returns the refreshed `ScreenSnapshot` as its observation.

use crate::agent::ui_bridge::UiBridge;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::json;
use std::sync::Arc;

/// One executable UI command.
pub struct AppTool {
    action: &'static str,
    description: &'static str,
    ui: Arc<UiBridge>,
}

impl AppTool {
    /// Builds one command tool.
    pub fn new(action: &'static str, description: &'static str, ui: Arc<UiBridge>) -> Self {
        Self {
            action,
            description,
            ui,
        }
    }
}

impl Tool for AppTool {
    fn spec(&self) -> ToolSpec {
        let parameters = match self.action {
            "app.navigate" => json!({
                "type": "object",
                "properties": { "view": { "type": "string", "enum": [
                    "story", "map", "split", "raw", "node",
                    "graph", "blueprint", "code", "diff", "terminal"
                ] } },
                "required": ["view"],
                "additionalProperties": false
            }),
            "app.focus" => json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["function", "class", "file", "module", "project"] },
                    "target": { "type": "string" }
                },
                "required": ["target"],
                "additionalProperties": false
            }),
            "app.openPanel" => json!({
                "type": "object",
                "properties": {
                    "panel": { "type": "string", "enum": ["assistant", "terminal", "inspector", "diff", "breadcrumbs"] },
                    "open": { "type": "boolean" }
                },
                "required": ["panel"],
                "additionalProperties": false
            }),
            "app.highlight" => json!({
                "type": "object",
                "properties": {
                    "nodeIds": { "type": "array", "items": { "type": "string" } },
                    "edgeIds": { "type": "array", "items": { "type": "string" } },
                    "file": { "type": "string" },
                    "line": { "type": "integer" },
                    "reason": { "type": "string" }
                },
                "additionalProperties": false
            }),
            "app.selectNode" => json!({
                "type": "object",
                "properties": { "nodeId": { "type": "string" } },
                "required": ["nodeId"],
                "additionalProperties": false
            }),
            _ => json!({
                "type": "object",
                "properties": { "mode": { "type": "string", "enum": ["simulate", "live"] } },
                "required": ["mode"],
                "additionalProperties": false
            }),
        };
        ToolSpec {
            name: self.action.to_owned(),
            description: self.description.to_owned(),
            parameters,
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let result = self.ui.command(self.action, call.args.clone());
        if result["ok"] == true {
            ToolResult::done(format!("{} acknowledged", self.action), result)
        } else {
            ToolResult::failed_with(
                result["error"]
                    .as_str()
                    .unwrap_or("the UI did not acknowledge the command")
                    .to_owned(),
                result,
            )
        }
    }
}

/// The six commands every scope may issue.
pub fn app_tools(ui: Arc<UiBridge>) -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(AppTool::new(
            "app.navigate",
            "Switch the canvas view: story, map, split, raw or node (graph/blueprint alias map, code aliases story, diff aliases split). 'terminal' opens the terminal panel.",
            Arc::clone(&ui),
        )),
        Box::new(AppTool::new(
            "app.focus",
            "Focus a function, class, file, module or the project.",
            Arc::clone(&ui),
        )),
        Box::new(AppTool::new(
            "app.openPanel",
            "Open or close a workspace panel.",
            Arc::clone(&ui),
        )),
        Box::new(AppTool::new(
            "app.highlight",
            "Highlight nodes, edges or a source line on the canvas.",
            Arc::clone(&ui),
        )),
        Box::new(AppTool::new(
            "app.selectNode",
            "Select one node on the canvas.",
            Arc::clone(&ui),
        )),
        Box::new(AppTool::new(
            "app.setInvokeMode",
            "Switch the next invoke between simulate and live.",
            ui,
        )),
    ]
}
