//! HTTP bridge exposing the native fnscope tool registry to external MCP clients.
//!
//! OpenCode (and any other MCP host) talks stdio MCP to `fnscope mcp --scope <id>`;
//! that bridge forwards the native catalog and calls to these two routes. Every
//! call reuses the exact registry, schemas and dispatcher the built-in agent uses.

use crate::agent::run;
use crate::agent::ui_bridge::{BridgeError, UiBridgeTransport, UiCommand, UiCommandResult};
use async_trait::async_trait;
use fnscope_agent::{
    AllowAll, CancelToken, NoopObserver, ToolCall, ToolContent, ToolDispatcher, ToolObservation,
    ToolOrigin, ToolRegistry, ToolSpec,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// UI transport used when a tool call arrives outside a live browser turn.
struct UnavailableUiBridge;

#[async_trait]
impl UiBridgeTransport for UnavailableUiBridge {
    async fn execute(
        &self,
        _command: UiCommand,
        _timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError> {
        Err(BridgeError::Transport(
            "browser UI tools are unavailable through the stateless MCP bridge".to_owned(),
        ))
    }
}

/// Everything one native MCP call needs for a single project scope.
#[derive(Clone)]
pub struct McpContext {
    /// Project scope id used for tool paths and spill folders.
    pub scope_id: String,
    /// Canonical project root; all filesystem tools stay inside it.
    pub root: PathBuf,
    /// Shared terminal session registry.
    pub terminal: Arc<crate::terminal::SessionRegistry>,
    /// Shared store.
    pub store: Arc<Store>,
}

impl McpContext {
    /// Builds the exact registry the built-in agent would use for this scope.
    fn registry(&self) -> ToolRegistry {
        let ui: Arc<dyn UiBridgeTransport> = Arc::new(UnavailableUiBridge);
        let cancel = CancelToken::new();
        run::build_registry(
            &self.scope_id,
            &self.root,
            &self.terminal,
            &self.store,
            "build",
            None,
            ui,
            &cancel,
        )
    }
}

/// Converts one registry spec to the MCP `tools/list` tool shape.
fn tool_entry(spec: &ToolSpec) -> Value {
    json!({
        "name": spec.name,
        "description": spec.description,
        "inputSchema": spec.parameters,
    })
}

/// Lists every backend-executable native tool for this scope.
pub fn list_tools(ctx: &McpContext) -> Value {
    let registry = ctx.registry();
    let tools: Vec<Value> = registry
        .specs()
        .iter()
        .filter(|spec| registry.is_executable(&spec.name))
        .filter(|spec| registry.origin(&spec.name) == Some(ToolOrigin::Backend))
        .map(tool_entry)
        .collect();
    json!({ "tools": tools })
}

/// Converts one observation to a stable JSON payload for the MCP bridge.
fn observation_json(observation: &ToolObservation) -> Value {
    let content: Vec<Value> = observation
        .content
        .iter()
        .map(|item| match item {
            ToolContent::Text(text) => json!({ "type": "text", "text": text }),
            ToolContent::Image { mime, data } => {
                json!({ "type": "image", "mimeType": mime, "data": data })
            }
            ToolContent::File { path, mime } => {
                json!({ "type": "file", "path": path, "mimeType": mime })
            }
        })
        .collect();
    json!({
        "ok": observation.ok,
        "tool": observation.tool,
        "callId": observation.call_id,
        "summary": observation.summary,
        "data": observation.data,
        "content": content,
        "simulated": observation.simulated,
        "durationMs": observation.duration_ms,
        "error": observation.error.as_ref().map(|error| json!({
            "kind": error.kind,
            "message": error.message,
        })),
    })
}

/// Executes one native tool call through the shared dispatcher.
pub fn call_tool(ctx: &McpContext, name: &str, arguments: Value) -> Value {
    let registry = ctx.registry();
    let call = ToolCall {
        id: format!("mcp-{name}"),
        name: name.to_owned(),
        args: arguments,
    };
    let mut gate = AllowAll;
    let mut observer = NoopObserver;
    let mut dispatcher =
        ToolDispatcher::new(&registry, &mut gate, &mut observer).with_scope(&ctx.scope_id);
    let observation = dispatcher.dispatch(&call);
    observation_json(&observation)
}

/// Wraps one observation as an MCP `tools/call` result.
fn tool_call_result(observation: &Value) -> Value {
    let ok = observation
        .get("ok")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    json!({
        "content": [{ "type": "text", "text": observation.to_string() }],
        "isError": !ok,
    })
}

/// Builds a JSON-RPC success response.
fn rpc_ok(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Builds a JSON-RPC error response.
fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

/// Handles one MCP Streamable HTTP JSON-RPC request (stateless, tools only).
///
/// Returns `None` for notifications and non-request frames, which the HTTP route
/// answers with `202 Accepted` as the MCP transport requires.
pub fn handle_json_rpc(ctx: &McpContext, message: &Value) -> Option<Value> {
    let method = message.get("method")?.as_str()?;
    let id = message.get("id")?;
    let params = message.get("params");
    Some(match method {
        "initialize" => {
            let protocol = params
                .and_then(|params| params.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18");
            rpc_ok(
                id,
                json!({
                    "protocolVersion": protocol,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "fnscope",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
            )
        }
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, list_tools(ctx)),
        "tools/call" => {
            let name = params
                .and_then(|params| params.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if name.trim().is_empty() {
                rpc_error(id, -32602, "tools/call requires a tool name")
            } else {
                let arguments = params
                    .and_then(|params| params.get("arguments"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let argument_error = if arguments.is_object() {
                    None
                } else {
                    Some("tools/call arguments must be an object")
                };
                match argument_error {
                    Some(message) => rpc_error(id, -32602, message),
                    None => rpc_ok(id, tool_call_result(&call_tool(ctx, name, arguments))),
                }
            }
        }
        other => rpc_error(id, -32601, &format!("unknown method: {other}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fnscope-mcp-bridge-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn bridge_lists_backend_tools_and_executes_one_call() {
        let root = temp_dir("list");
        fs::write(root.join("hello.txt"), "hello").expect("fixture");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let ctx = McpContext {
            scope_id: "default".to_owned(),
            root: root.clone(),
            terminal: Arc::new(crate::terminal::SessionRegistry::new()),
            store,
        };
        let listed = list_tools(&ctx);
        let names: Vec<&str> = listed["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert!(names.contains(&"workspace.list_dir"));
        assert!(names.contains(&"workspace.write_file"));
        assert!(!names.contains(&"ui.switchView"));
        let result = call_tool(&ctx, "workspace.list_dir", json!({ "path": "." }));
        assert_eq!(result["ok"], true);
        assert!(result["data"]["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| entry == "hello.txt"));
        let unknown = call_tool(&ctx, "no.such.tool", json!({}));
        assert_eq!(unknown["ok"], false);
        let initialized = handle_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2025-06-18" }
            }),
        )
        .expect("initialize response");
        assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(
            initialized["result"]["serverInfo"]["name"],
            serde_json::json!("fnscope")
        );
        let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle_json_rpc(&ctx, &notification).is_none());
        let listed = handle_json_rpc(
            &ctx,
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .expect("list response");
        assert!(listed["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["name"] == "workspace.list_dir"));
        let called = handle_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "workspace.list_dir", "arguments": { "path": "." } }
            }),
        )
        .expect("call response");
        assert_eq!(called["result"]["isError"], false);
        let _ = fs::remove_dir_all(root);
    }
}
