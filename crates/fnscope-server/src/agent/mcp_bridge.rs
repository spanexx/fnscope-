//! HTTP bridge exposing the native fnscope tool registry to external MCP clients.
//!
//! OpenCode (and any other MCP host) talks stdio MCP to `fnscope mcp --scope <id>`;
//! that bridge forwards the native catalog and calls to these two routes. Every
//! call reuses the exact registry, schemas and dispatcher the built-in agent uses.

use crate::agent::code_mode::{code_run_spec, CodeContext, CodeTool, CODE_TOOL_NAME};
use crate::agent::permission::ServerPermission;
use crate::agent::run;
use crate::agent::ui_bridge::{BridgeError, UiBridgeTransport, UiCommand, UiCommandResult};
use async_trait::async_trait;
use fnscope_agent::tool_names::resolve_tool_name;
use fnscope_agent::{
    CancelToken, NoopObserver, Tool, ToolCall, ToolContent, ToolDispatcher, ToolObservation,
    ToolOrigin, ToolRegistry, ToolSpec,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// UI transport used in tests or when no live UI bridge was composed.
pub(crate) struct UnavailableUiBridge;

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
    /// Project scope id used for paths and scope validation.
    pub scope_id: String,
    /// Scope id used for tool spill folders / child scopes (the live execution scope when active).
    pub tool_scope_id: String,
    /// Canonical project root; all filesystem tools stay inside it.
    pub root: PathBuf,
    /// Shared terminal session registry.
    pub terminal: Arc<crate::terminal::SessionRegistry>,
    /// Shared store.
    pub store: Arc<Store>,
    /// Live UI transport (Tauri IPC or SSE) used by screen/UI tools.
    pub ui: Arc<dyn UiBridgeTransport>,
    /// Effective tool interface (`mcp`, `cli`, `both` or `code`) of this server.
    pub tool_mode: String,
    /// Assistant session that owns Code Mode permission rules and traces.
    pub session_id: String,
    /// Turn mode for calls that carry none (`build` for the stateless MCP route).
    pub mode: String,
    /// Access level for calls that carry none (`full` for the stateless MCP route).
    pub access: String,
    /// Per-session allowlist; empty allows every tool.
    pub allowed_tools: Vec<String>,
    /// Hard read-only flag applied to every call and nested script call.
    pub read_only: bool,
    /// Coordinator that syncs Code Mode file mutations back into the graph.
    pub(crate) rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
}

impl McpContext {
    /// Builds the exact registry the built-in agent would use for this scope.
    fn registry(&self) -> ToolRegistry {
        let cancel = CancelToken::new();
        run::build_registry(
            &self.tool_scope_id,
            &self.root,
            &self.terminal,
            &self.store,
            "build",
            &self.tool_mode,
            false,
            None,
            Arc::clone(&self.ui),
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

/// Lists every executable fnscope tool (backend and screen/UI) for this scope.
///
/// Code Mode narrows the surface to the one `code.run` entry; its spec is read
/// from `code_mode` so the MCP host and the built-in loop can never drift.
pub fn list_tools(ctx: &McpContext) -> Value {
    if ctx.tool_mode == "code" {
        let registry = ctx.registry();
        return json!({ "tools": [tool_entry(&code_run_spec(
            &registry,
            &ctx.mode,
            &ctx.allowed_tools
        ))] });
    }
    let registry = ctx.registry();
    let tools: Vec<Value> = registry
        .specs()
        .iter()
        .filter(|spec| registry.is_executable(&spec.name))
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
    call_tool_with_mode_access(ctx, name, arguments, None, None)
}

/// Executes one native call with an optional turn-policy override.
///
/// The stateless REST route carries the caller's mode/access, while the MCP
/// JSON-RPC route carries none and keeps the context defaults. Legacy tool modes
/// ignore the override exactly as they ignored the request policy before.
pub fn call_tool_with_mode_access(
    ctx: &McpContext,
    name: &str,
    arguments: Value,
    mode: Option<&str>,
    access: Option<&str>,
) -> Value {
    if ctx.tool_mode == "code" {
        return call_code_tool(ctx, name, arguments, mode, access);
    }
    let registry = ctx.registry();
    // Hosts may send `fnscope_<namespace>_<tool>` or a bare suffix; dispatch on the
    // canonical name while keeping the caller's spelling for the call id.
    let dispatch_name = crate::agent::mcp::resolve_registry_tool_name(&registry, name)
        .unwrap_or_else(|| name.to_owned());
    let call = ToolCall {
        id: format!("mcp-{name}"),
        name: dispatch_name.clone(),
        args: arguments,
    };
    // The same policy a direct call uses, not a blanket allow: plan denies
    // mutations, limited asks, full allows standard mutations. Both stateless
    // routes (REST and MCP JSON-RPC) have no UI prompt channel, so an Ask must
    // fail closed instead of waiting 600s for an answer nobody can send.
    let gate_mode = crate::agent::mode::normalize_mode(bridge_override(mode, ctx.mode.as_str()));
    let gate_access =
        crate::agent::mode::normalize_access(bridge_override(access, ctx.access.as_str()));
    let mut gate = ServerPermission::for_session_with_headless(
        &ctx.tool_scope_id,
        &gate_mode,
        &gate_access,
        Arc::clone(&ctx.store),
        &ctx.session_id,
        true,
    )
    .with_policy(&ctx.allowed_tools, ctx.read_only);
    let mut observer = NoopObserver;
    let mut dispatcher =
        ToolDispatcher::new(&registry, &mut gate, &mut observer).with_scope(&ctx.tool_scope_id);
    let mut observation = dispatcher.dispatch(&call);
    if dispatch_name.as_str() != name && !observation.ok {
        // The alias resolved, so the failure is about arguments or execution:
        // keep the caller's spelling visible so a retry can correct the right call.
        let note = format!(" (requested as `{name}`)");
        observation.summary.push_str(&note);
        if let Some(error) = observation.error.as_mut() {
            error.message.push_str(&note);
        }
    }
    observation_json(&observation)
}

/// Normalizes an optional request policy override at the bridge boundary.
///
/// An empty/whitespace override means "not supplied": use the context default.
/// Non-empty values go through the one shared normalizer (§32 mode/access).
fn bridge_override<'a>(value: Option<&'a str>, fallback: &'a str) -> &'a str {
    value
        .map(str::trim)
        .filter(|candidate| !candidate.is_empty())
        .unwrap_or(fallback)
}

/// Runs the one executable Code Mode tool, or rejects any other name.
///
/// The script's nested calls are authorized inside `CodeTool` by the same
/// `ServerPermission` policy, with `mode`/`access` taken from the request when
/// the stateless route supplied them.
fn call_code_tool(
    ctx: &McpContext,
    name: &str,
    arguments: Value,
    mode: Option<&str>,
    access: Option<&str>,
) -> Value {
    let call_id = format!("mcp-{name}");
    // The shared resolver keeps `code.run`, `code_run` and `fnscope_code_run`
    // spelling rules identical to every other host-facing tool name.
    let canonical = resolve_tool_name(name, &[CODE_TOOL_NAME.to_owned()]);
    if canonical.as_deref() != Some(CODE_TOOL_NAME) {
        let call = ToolCall {
            id: call_id,
            name: name.to_owned(),
            args: arguments,
        };
        return observation_json(&ToolObservation::failed(
            &call,
            "not_found",
            format!("tool {name} is not available in Code Mode"),
        ));
    }
    // An empty override is "not supplied"; the context default is the policy the
    // stateless MCP route has always used (build/full). The shared normalizer
    // canonicalizes both spellings, so `PLAN`/`LIMITED` reach the same gate,
    // listing and manifest rules as their lowercase forms.
    let raw_mode = bridge_override(mode, ctx.mode.as_str());
    let mode = crate::agent::mode::normalize_mode(raw_mode);
    let raw_access = bridge_override(access, ctx.access.as_str());
    let access = crate::agent::mode::normalize_access(raw_access);
    let call = ToolCall {
        id: call_id,
        name: CODE_TOOL_NAME.to_owned(),
        args: arguments,
    };
    let tool = CodeTool::new(
        &ctx.tool_scope_id,
        ctx.root.clone(),
        Arc::clone(&ctx.terminal),
        Arc::clone(&ctx.store),
        &mode,
        Arc::clone(&ctx.ui),
        CancelToken::new(),
        CodeContext {
            session_id: ctx.session_id.clone(),
            access,
            rescan: ctx.rescan.clone(),
            project_scope_id: ctx.scope_id.clone(),
            headless: true,
            allowed_tools: ctx.allowed_tools.clone(),
            read_only: ctx.read_only,
        },
    );
    let started = std::time::Instant::now();
    let result = tool.execute(&call);
    let observation = ToolObservation::from_result_in_scope(
        &call,
        result,
        started.elapsed(),
        ToolOrigin::for_name(CODE_TOOL_NAME),
        &ctx.tool_scope_id,
    );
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

/// Handles one JSON-RPC request, tracing method/tool/ok/duration when a turn is live.
pub fn handle_traced_json_rpc(
    ctx: &McpContext,
    request: &Value,
    tracer: Option<&crate::agent::trace::Tracer>,
) -> Option<Value> {
    let Some(tracer) = tracer else {
        return handle_json_rpc(ctx, request);
    };
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_owned();
    let tool = request
        .pointer("/params/name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let started = std::time::Instant::now();
    let response = handle_json_rpc(ctx, request);
    let elapsed = started.elapsed().as_millis();
    let rpc_error = response
        .as_ref()
        .and_then(|value| value.pointer("/error/message"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let tool_failed = response
        .as_ref()
        .and_then(|value| value.pointer("/result/isError"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let ok = rpc_error.is_none() && !tool_failed;
    let detail = rpc_error.clone().or_else(|| {
        if !tool_failed {
            return None;
        }
        response
            .as_ref()
            .and_then(|value| value.pointer("/result/content/0/text"))
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|observation| {
                observation
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| observation.get("summary").and_then(Value::as_str))
                    .map(str::to_owned)
            })
    });
    let mut data = json!({
        "method": method,
        "tool": tool,
        "ok": ok,
        "durationMs": elapsed,
    });
    if let Some(detail) = &detail {
        data["detail"] = json!(detail.chars().take(400).collect::<String>());
    }
    let label = if tool.is_empty() {
        method.clone()
    } else {
        format!("{method} {tool}")
    };
    let suffix = detail
        .as_deref()
        .map(|text| format!(" ({})", text.chars().take(160).collect::<String>()))
        .unwrap_or_default();
    tracer.record(
        if method == "tools/call" {
            "mcp.call"
        } else {
            "mcp.request"
        },
        format!("{label} ok={ok} {elapsed}ms{suffix}"),
        Some(data),
    );
    response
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

    /// Builds a bridge context over a fresh store in `root`.
    fn test_context(root: &std::path::Path, tool_mode: &str) -> McpContext {
        McpContext {
            scope_id: "default".to_owned(),
            tool_scope_id: "default".to_owned(),
            root: root.to_path_buf(),
            terminal: Arc::new(crate::terminal::SessionRegistry::new()),
            store: Arc::new(Store::open(root.join("fnscope.db")).expect("store")),
            ui: Arc::new(UnavailableUiBridge),
            tool_mode: tool_mode.to_owned(),
            session_id: String::new(),
            mode: "build".to_owned(),
            access: "full".to_owned(),
            allowed_tools: Vec::new(),
            read_only: false,
            rescan: None,
        }
    }

    #[test]
    fn plan_mode_over_the_mcp_route_denies_mutations_and_keeps_reads() {
        let root = temp_dir("plan-gate");
        let ctx = test_context(&root, "mcp");
        let denied = call_tool_with_mode_access(
            &ctx,
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Room" } }),
            Some(" PLAN "),
            Some(" FULL "),
        );
        assert_eq!(denied["ok"], false, "{denied}");
        assert_eq!(denied["error"]["kind"], "permission", "{denied}");
        let listed = call_tool_with_mode_access(
            &ctx,
            "workspace.list_dir",
            json!({ "path": "." }),
            Some(" plan "),
            Some("full"),
        );
        assert_eq!(listed["ok"], true, "{listed}");
    }

    #[test]
    fn limited_access_without_a_live_ui_fails_closed_over_the_mcp_route() {
        let root = temp_dir("limited-gate");
        let ctx = test_context(&root, "mcp");
        // No browser turn is attached to a stateless RPC call, so the route asks
        // nobody and fails closed instead of hanging for the 600s timeout.
        let rejected = call_tool_with_mode_access(
            &ctx,
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Room" } }),
            Some("build"),
            Some(" LIMITED "),
        );
        assert_eq!(rejected["ok"], false, "{rejected}");
        assert_eq!(
            rejected["error"]["kind"], "permission_unavailable",
            "{rejected}"
        );
    }

    #[test]
    fn allowlist_and_read_only_apply_over_the_stateless_mcp_route() {
        let root = temp_dir("policy-gate");
        std::fs::write(root.join("hello.txt"), "hello").expect("fixture");
        let mut ctx = test_context(&root, "mcp");
        ctx.allowed_tools = vec!["workspace.list_dir".to_owned()];
        let allowed = call_tool_with_mode_access(
            &ctx,
            "workspace.list_dir",
            json!({ "path": "." }),
            Some("build"),
            Some("full"),
        );
        assert_eq!(allowed["ok"], true, "{allowed}");
        for name in ["workspace.write_file", "workspace.read_file"] {
            let args = if name == "workspace.read_file" {
                json!({ "path": "hello.txt" })
            } else {
                json!({ "path": "hello.txt", "content": "x" })
            };
            let denied = call_tool_with_mode_access(&ctx, name, args, Some("build"), Some("full"));
            assert_eq!(denied["ok"], false, "{name}: {denied}");
            assert_eq!(denied["error"]["kind"], "permission", "{name}: {denied}");
            assert_eq!(denied["tool"], name, "{name}: {denied}");
            assert!(denied["error"]["message"]
                .as_str()
                .unwrap_or("")
                .contains(&format!("permission denied: {name}")));
        }
        ctx.allowed_tools = Vec::new();
        ctx.read_only = true;
        let mutated = call_tool_with_mode_access(
            &ctx,
            "workspace.write_file",
            json!({ "path": "src/new.ts", "content": "x" }),
            Some("build"),
            Some("full"),
        );
        assert_eq!(mutated["ok"], false, "{mutated}");
        assert_eq!(mutated["error"]["kind"], "permission", "{mutated}");
        assert!(!root.join("src/new.ts").exists());
        let read = call_tool_with_mode_access(
            &ctx,
            "workspace.list_dir",
            json!({ "path": "." }),
            Some("build"),
            Some("full"),
        );
        assert_eq!(read["ok"], true, "{read}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn code_mode_description_hides_tools_outside_the_allowlist() {
        let root = temp_dir("code-policy");
        let mut ctx = test_context(&root, "code");
        ctx.allowed_tools = vec!["workspace.read_file".to_owned()];
        let listed = list_tools(&ctx);
        let description = listed["tools"][0]["description"].as_str().unwrap_or("");
        assert!(
            description.contains("fnscope.workspace.read_file("),
            "{description}"
        );
        assert!(
            !description.contains("fnscope.workspace.write_file("),
            "{description}"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bridge_lists_backend_tools_and_executes_one_call() {
        let root = temp_dir("list");
        fs::write(root.join("hello.txt"), "hello").expect("fixture");
        let ctx = test_context(&root, "mcp");
        let listed = list_tools(&ctx);
        let names: Vec<&str> = listed["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert!(names.contains(&"workspace.list_dir"));
        assert!(names.contains(&"workspace.write_file"));
        assert!(names.contains(&"ui.switchView"));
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

    #[test]
    fn tools_call_resolves_mcp_spellings_and_keeps_the_catalog() {
        let root = temp_dir("aliases");
        let ctx = test_context(&root, "mcp");
        let catalog = ctx.registry().specs().len();
        // Empty arguments fail validation, which proves the alias reached the
        // canonical spec instead of failing as an unknown tool.
        let result = call_tool(&ctx, "fnscope_upsertDraft", json!({}));
        assert_eq!(result["ok"], false);
        assert_eq!(result["tool"], "blueprint.upsertDraft");
        let summary = result["summary"].as_str().unwrap_or("");
        assert!(summary.contains("blueprint.upsertDraft"), "{summary}");
        assert!(
            summary.contains("requested as `fnscope_upsertDraft`"),
            "{summary}"
        );
        assert!(!summary.contains("unknown tool"), "{summary}");
        // Normalization never adds or drops an advertised tool.
        assert_eq!(ctx.registry().specs().len(), catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn traced_mcp_calls_record_method_tool_and_outcome() {
        let root = temp_dir("traced");
        fs::write(root.join("hello.txt"), "hello").expect("fixture");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let tracer =
            crate::agent::trace::Tracer::new(Arc::clone(&store), session.id.clone(), "s1", None);
        let ctx = McpContext {
            scope_id: "default".to_owned(),
            tool_scope_id: "default".to_owned(),
            root: root.clone(),
            terminal: Arc::new(crate::terminal::SessionRegistry::new()),
            store: Arc::clone(&store),
            ui: Arc::new(UnavailableUiBridge),
            tool_mode: "mcp".to_owned(),
            session_id: session.id.clone(),
            mode: "build".to_owned(),
            access: "full".to_owned(),
            allowed_tools: Vec::new(),
            read_only: false,
            rescan: None,
        };
        let init = handle_traced_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2025-06-18" }
            }),
            Some(&tracer),
        )
        .expect("initialize response");
        assert_eq!(init["result"]["serverInfo"]["name"], "fnscope");
        let ok = handle_traced_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "workspace.list_dir", "arguments": { "path": "." } }
            }),
            Some(&tracer),
        )
        .expect("call response");
        assert_eq!(ok["result"]["isError"], false);
        let failed = handle_traced_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "no.such.tool", "arguments": {} }
            }),
            Some(&tracer),
        )
        .expect("failed call response");
        assert_eq!(failed["result"]["isError"], true);
        // No tracer leaves behavior and the trace log untouched.
        assert!(handle_traced_json_rpc(
            &ctx,
            &json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }),
            None
        )
        .is_some());

        let traces = store
            .list_agent_traces(&session.id, "s1", 0)
            .expect("traces");
        assert_eq!(traces.len(), 3);
        assert_eq!(traces[0].stage, "mcp.request");
        assert!(traces[0].message.contains("initialize ok=true"));
        assert_eq!(traces[1].stage, "mcp.call");
        assert!(traces[1]
            .message
            .contains("tools/call workspace.list_dir ok=true"));
        assert!(traces[2].message.contains("ok=false"));
        let _ = fs::remove_dir_all(root);
    }

    #[derive(Default)]
    struct RecordingUiBridge {
        actions: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait]
    impl UiBridgeTransport for RecordingUiBridge {
        async fn execute(
            &self,
            command: UiCommand,
            _timeout: Duration,
        ) -> Result<UiCommandResult, BridgeError> {
            self.actions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(format!("{command:?}"));
            Ok(UiCommandResult {
                ok: true,
                command_id: command.command_id.clone(),
                action: command.action,
                params: command.params,
                snapshot: json!({ "activeView": "map", "ok": true }),
                image: None,
                data: Some(json!({ "changed": true })),
                timed_out: false,
                error: None,
            })
        }
    }

    #[test]
    fn ui_switch_view_dispatches_through_the_live_bridge() {
        let root = temp_dir("ui-tool");
        fs::write(root.join("hello.txt"), "hello").expect("fixture");
        let bridge = Arc::new(RecordingUiBridge::default());
        let ctx = McpContext {
            scope_id: "project-test".to_owned(),
            tool_scope_id: "s7".to_owned(),
            root: root.clone(),
            terminal: Arc::new(crate::terminal::SessionRegistry::new()),
            store: Arc::new(Store::open(root.join("fnscope.db")).expect("store")),
            ui: Arc::clone(&bridge) as Arc<dyn UiBridgeTransport>,
            tool_mode: "mcp".to_owned(),
            session_id: String::new(),
            mode: "build".to_owned(),
            access: "full".to_owned(),
            allowed_tools: Vec::new(),
            read_only: false,
            rescan: None,
        };
        let result = call_tool(&ctx, "ui.switchView", json!({ "view": "map" }));
        assert_eq!(result["ok"], true);
        let actions = bridge
            .actions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(actions.len(), 1);
        assert!(actions[0].contains("ui.switchView"));
        assert!(actions[0].contains("map"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn code_mode_lists_only_code_run() {
        let root = temp_dir("code-list");
        let ctx = test_context(&root, "code");
        let listed = list_tools(&ctx);
        let tools = listed["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], CODE_TOOL_NAME);
        let spec = code_run_spec(&ctx.registry(), &ctx.mode, &ctx.allowed_tools);
        assert_eq!(tools[0]["description"], spec.description);
        assert_eq!(tools[0]["inputSchema"], spec.parameters);
        let rpc = handle_json_rpc(
            &ctx,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        )
        .expect("list response");
        assert_eq!(rpc["result"]["tools"], listed["tools"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn code_mode_rejects_other_tool_calls() {
        let root = temp_dir("code-reject");
        let ctx = test_context(&root, "code");
        let rejected = call_tool(&ctx, "workspace.list_dir", json!({ "path": "." }));
        assert_eq!(rejected["ok"], false);
        assert_eq!(rejected["tool"], "workspace.list_dir");
        assert_eq!(rejected["error"]["kind"], "not_found");
        let summary = rejected["summary"].as_str().unwrap_or("");
        assert!(summary.contains("not available in Code Mode"), "{summary}");
        let rpc = handle_json_rpc(
            &ctx,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "workspace.list_dir", "arguments": { "path": "." } }
            }),
        )
        .expect("call response");
        assert_eq!(rpc["result"]["isError"], true);
        // The alias rule is the shared one: the one advertised tool resolves.
        assert_eq!(
            resolve_tool_name("fnscope_code_run", &[CODE_TOOL_NAME.to_owned()]).as_deref(),
            Some(CODE_TOOL_NAME)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn mcp_modes_keep_the_full_tool_catalog() {
        let root = temp_dir("full-catalog");
        for tool_mode in ["mcp", "both", "cli"] {
            let ctx = test_context(&root, tool_mode);
            let listed = list_tools(&ctx);
            let names: Vec<&str> = listed["tools"]
                .as_array()
                .expect("tools")
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .collect();
            assert!(names.len() > 1, "{tool_mode}: {names:?}");
            assert!(names.contains(&"workspace.list_dir"), "{tool_mode}");
            assert!(
                !names.contains(&CODE_TOOL_NAME),
                "{tool_mode} must not advertise code.run"
            );
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn code_mode_honors_the_request_mode_for_nested_calls() {
        let root = temp_dir("code-plan");
        fs::create_dir_all(root.join("src")).expect("src");
        let ctx = test_context(&root, "code");
        let result = call_tool_with_mode_access(
            &ctx,
            CODE_TOOL_NAME,
            json!({
                "code": "try {\n\
                           await fnscope.workspace.write_file({ path: 'src/x.ts', content: 'x' });\n\
                           return { ran: true };\n\
                         } catch (error) {\n\
                           return { kind: error.kind, message: error.message };\n\
                         }"
            }),
            Some(" PLAN "),
            None,
        );
        assert_eq!(result["ok"], true, "{}", result["summary"]);
        assert_eq!(
            result["data"]["result"]["kind"], "permission",
            "{}",
            result["data"]
        );
        assert!(!root.join("src/x.ts").exists(), "plan mode never writes");
        let _ = fs::remove_dir_all(root);
    }
}
