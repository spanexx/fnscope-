//! Minimal MCP stdio bridge: one child process, newline-delimited JSON-RPC.
//!
//! The tool surface stays in `fnscope-agent`; this module only implements the
//! transport so external servers plug in behind the same permission policy.

use fnscope_agent::tool_names::resolve_tool_name;
use fnscope_agent::{register_mcp_tools, McpClient, McpToolDescriptor, ToolRegistry};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// One configured MCP server.
#[derive(Clone, Debug, Deserialize)]
pub struct McpServerConfig {
    /// Prefix used for registered tool names.
    pub name: String,
    /// Executable to spawn.
    pub command: String,
    /// Arguments passed to the executable.
    #[serde(default)]
    pub args: Vec<String>,
}

/// Environment variable holding a JSON array of [`McpServerConfig`].
pub const MCP_SERVERS_ENV: &str = "FNSCOPE_MCP_SERVERS";

/// A spawned MCP server plus its request ids.
pub struct StdioMcpClient {
    name: String,
    child: Mutex<Session>,
    next_id: AtomicU64,
}

struct Session {
    process: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl StdioMcpClient {
    /// Spawns one server; `None` when the command cannot be started.
    pub fn spawn(config: &McpServerConfig) -> Option<Self> {
        let mut process = Command::new(&config.command);
        super::process::hide_console(&mut process);
        let mut process = process
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = process.stdin.take()?;
        let stdout = BufReader::new(process.stdout.take()?);
        Some(Self {
            name: config.name.clone(),
            child: Mutex::new(Session {
                process,
                stdin,
                stdout,
            }),
            next_id: AtomicU64::new(1),
        })
    }

    /// Sends a request and waits for the matching response line.
    fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mut session = self
            .child
            .lock()
            .map_err(|_| "MCP session is poisoned".to_owned())?;
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(session.stdin, "{line}").map_err(|error| format!("MCP write failed: {error}"))?;
        session
            .stdin
            .flush()
            .map_err(|error| format!("MCP flush failed: {error}"))?;
        loop {
            let mut raw = String::new();
            let read = session
                .stdout
                .read_line(&mut raw)
                .map_err(|error| format!("MCP read failed: {error}"))?;
            if read == 0 {
                return Err("MCP server closed its stdout".to_owned());
            }
            let Ok(value) = serde_json::from_str::<Value>(raw.trim()) else {
                continue;
            };
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = value.get("error") {
                return Err(error.to_string());
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    /// Performs the initialize handshake once per process.
    fn initialize(&self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "fnscope", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        // Notifications carry no id and expect no response.
        let mut session = self
            .child
            .lock()
            .map_err(|_| "MCP session is poisoned".to_owned())?;
        writeln!(
            session.stdin,
            "{}",
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .map_err(|error| format!("MCP write failed: {error}"))?;
        session
            .stdin
            .flush()
            .map_err(|error| format!("MCP flush failed: {error}"))
    }
}

impl McpClient for StdioMcpClient {
    fn list_tools(&self, server: &str) -> Result<Vec<McpToolDescriptor>, String> {
        if server != self.name {
            return Err(format!("unknown MCP server: {server}"));
        }
        self.initialize()?;
        let result = self.request("tools/list", json!({}))?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .ok_or_else(|| "tools/list returned no tools array".to_owned())?;
        Ok(tools
            .iter()
            .filter_map(|tool| {
                let name = tool.get("name").and_then(Value::as_str)?.to_owned();
                Some(McpToolDescriptor {
                    name,
                    description: tool
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    input_schema: tool
                        .get("inputSchema")
                        .cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
                })
            })
            .collect())
    }

    fn call_tool(&self, server: &str, tool: &str, args: Value) -> Result<String, String> {
        if server != self.name {
            return Err(format!("unknown MCP server: {server}"));
        }
        let result = self.request("tools/call", json!({ "name": tool, "arguments": args }))?;
        let content = result
            .get("content")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if content.is_empty() {
            return Ok(result.to_string());
        }
        Ok(content)
    }
}

impl Drop for StdioMcpClient {
    fn drop(&mut self) {
        if let Ok(mut session) = self.child.lock() {
            let _ = session.process.kill();
            let _ = session.process.wait();
        }
    }
}

/// Parses `FNSCOPE_MCP_SERVERS` and registers every server's tools.
///
/// A missing or malformed variable is not fatal: the agent still runs with the
/// built-in catalog.
pub fn register_configured_mcp(registry: &mut ToolRegistry) -> usize {
    let Ok(raw) = std::env::var(MCP_SERVERS_ENV) else {
        return 0;
    };
    let Ok(configs) = serde_json::from_str::<Vec<McpServerConfig>>(&raw) else {
        return 0;
    };
    let mut registered = 0;
    for config in configs {
        let Some(client) = StdioMcpClient::spawn(&config) else {
            continue;
        };
        let client: Arc<dyn McpClient> = Arc::new(client);
        if let Ok(count) = register_mcp_tools(registry, &config.name, client) {
            registered += count;
        }
    }
    registered
}

/// Resolves one incoming MCP tool name against the registry's advertised names.
///
/// Hosts spell tools as `fnscope_<namespace>_<tool>` while the catalog uses
/// `<namespace>.<tool>`; the shared resolver accepts either and rejects ambiguous
/// aliases. The advertised list itself is never rewritten.
pub(crate) fn resolve_registry_tool_name(
    registry: &ToolRegistry,
    requested: &str,
) -> Option<String> {
    let known: Vec<String> = registry
        .specs()
        .iter()
        .map(|spec| spec.name.clone())
        .collect();
    resolve_tool_name(requested, &known)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_agent::ToolCall;

    fn node_binary() -> Option<String> {
        let candidate = std::env::var("FNSCOPE_NODE").unwrap_or_else(|_| "node".to_owned());
        let ok = std::process::Command::new(&candidate)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        ok.then_some(candidate)
    }

    /// Writes a minimal newline-delimited JSON-RPC MCP server.
    fn fake_server(path: &std::path::Path) {
        let script = r#"
const readline = require('readline');
const rl = readline.createInterface({ input: process.stdin });
rl.on('line', (line) => {
  const request = JSON.parse(line);
  if (!request.id) return;
  let result = {};
  if (request.method === 'initialize') result = { protocolVersion: '2024-11-05', capabilities: {} };
  if (request.method === 'tools/list') result = { tools: [
    { name: 'echo', description: 'Echo text', inputSchema: { type: 'object', properties: { text: { type: 'string' } } } }
  ] };
  if (request.method === 'tools/call') result = { content: [{ type: 'text', text: 'echo:' + request.params.arguments.text }] };
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: request.id, result }) + '\n');
});
"#;
        std::fs::write(path, script).expect("server script");
    }

    #[test]
    fn incoming_tool_names_resolve_without_changing_the_catalog() {
        let mut registry = ToolRegistry::new();
        registry.register_spec(fnscope_agent::ToolSpec::object(
            "blueprint.upsertSchema",
            "schema",
            &[],
        ));
        registry.register_spec(fnscope_agent::ToolSpec::object(
            "blueprint.upsertDraft",
            "draft",
            &[],
        ));
        let catalog = registry.specs().len();
        assert_eq!(
            resolve_registry_tool_name(&registry, "fnscope_upsertDraft").as_deref(),
            Some("blueprint.upsertDraft")
        );
        assert_eq!(
            resolve_registry_tool_name(&registry, "fnscope_blueprint_upsertSchema").as_deref(),
            Some("blueprint.upsertSchema")
        );
        assert_eq!(resolve_registry_tool_name(&registry, "no.such.tool"), None);
        // Normalization is a lookup only: it never adds or removes an advertised tool.
        assert_eq!(registry.specs().len(), catalog);
    }

    #[test]
    fn stdio_bridge_lists_and_calls_a_tool() {
        let Some(node) = node_binary() else {
            eprintln!("SKIP MCP test: node is not installed");
            return;
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fnscope-mcp-{stamp}"));
        std::fs::create_dir_all(&dir).expect("dir");
        let script = dir.join("server.js");
        fake_server(&script);
        let config = McpServerConfig {
            name: "fake".to_owned(),
            command: node,
            args: vec![script.to_string_lossy().into_owned()],
        };
        let client: Arc<dyn McpClient> = Arc::new(StdioMcpClient::spawn(&config).expect("spawn"));
        let mut registry = ToolRegistry::new();
        let count = register_mcp_tools(&mut registry, "fake", client).expect("register");
        assert_eq!(count, 1);
        assert!(registry.specs().iter().any(|spec| spec.name == "fake_echo"));
        let result = registry.execute(&ToolCall {
            id: "call-echo".to_owned(),
            name: "fake_echo".to_owned(),
            args: json!({ "text": "hi" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.summary, "echo:hi");
        let _ = std::fs::remove_dir_all(dir);
    }
}
