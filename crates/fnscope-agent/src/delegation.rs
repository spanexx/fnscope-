//! Sub-agent delegation and the external-harness / MCP bridge.
//!
//! The controller only sees one more tool (`task`). Everything that actually
//! spawns a child scope or talks to an external runtime sits behind a trait, so
//! the core crate never depends on a transport.

use crate::tools::{Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};
use serde_json::{json, Value};
use std::sync::Arc;

/// One delegated request as the model supplied it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRequest {
    /// What the child agent should accomplish.
    pub prompt: String,
    /// `explore`, `plan` or `build`.
    pub subagent_type: String,
    /// Short label shown on the nested scope.
    pub description: String,
}

impl TaskRequest {
    /// Reads a `task` call, rejecting an unknown sub-agent type.
    pub fn from_call(call: &ToolCall) -> Result<Self, String> {
        let prompt = call
            .args
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if prompt.is_empty() {
            return Err("prompt is required".to_owned());
        }
        let subagent_type = call
            .args
            .get("subagent_type")
            .and_then(Value::as_str)
            .unwrap_or("explore")
            .trim()
            .to_owned();
        if !matches!(subagent_type.as_str(), "explore" | "plan" | "build") {
            return Err(format!(
                "subagent_type must be explore, plan or build, not {subagent_type}"
            ));
        }
        let description = call
            .args
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        Ok(Self {
            prompt: prompt.to_owned(),
            subagent_type,
            description: if description.is_empty() {
                prompt.chars().take(60).collect()
            } else {
                description
            },
        })
    }
}

/// What the child scope produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskOutcome {
    /// Child scope id, always `s<parent>.<k>`.
    pub scope_id: String,
    /// Concise answer handed back to the parent model.
    pub answer: String,
    /// Steps the child used.
    pub steps: usize,
    /// Sealing reason (`final`, `stuck`, ...).
    pub sealed: String,
}

/// Anything that can run a delegated task: the local sub-agent or an external
/// harness (OpenHands, OpenCode, ACP, ...).
pub trait ExternalHarness: Send + Sync {
    /// Runs one task to completion and returns a concise summary.
    fn run(&self, request: &TaskRequest) -> Result<TaskOutcome, String>;
}

/// The `task` tool exposed to the parent agent.
pub struct TaskTool {
    harness: Arc<dyn ExternalHarness>,
}

impl TaskTool {
    /// Binds the tool to one harness.
    pub fn new(harness: Arc<dyn ExternalHarness>) -> Self {
        Self { harness }
    }
}

impl Tool for TaskTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "task",
            "Delegate a self-contained subtask to a child agent scope. Returns a concise summary.",
            &[
                ("prompt", "string", true),
                ("subagent_type", "string", false),
                ("description", "string", false),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let request = match TaskRequest::from_call(call) {
            Ok(request) => request,
            Err(error) => return ToolResult::failed(error),
        };
        match self.harness.run(&request) {
            Ok(outcome) => {
                let answer_text = outcome.answer.trim().replace('\n', " ");
                let answer_text = if answer_text.chars().count() > 400 {
                    answer_text.chars().take(400).collect::<String>() + "..."
                } else {
                    answer_text
                };
                ToolResult::done(
                    format!(
                        "{} sealed after {} steps: {}",
                        outcome.scope_id, outcome.steps, answer_text
                    ),
                    json!({
                        "childScopeId": outcome.scope_id,
                        "subagentType": request.subagent_type,
                        "answer": outcome.answer,
                        "steps": outcome.steps,
                        "sealed": outcome.sealed,
                    }),
                )
            }
            Err(error) => ToolResult::failed(format!("delegation failed: {error}")),
        }
    }
}

/// One tool advertised by an MCP server.
#[derive(Clone, Debug, PartialEq)]
pub struct McpToolDescriptor {
    /// Tool name as the server reports it.
    pub name: String,
    /// Human/model description.
    pub description: String,
    /// Input JSON Schema.
    pub input_schema: Value,
}

/// Minimal MCP client boundary; transports are supplied by the server.
pub trait McpClient: Send + Sync {
    /// Lists the tools one named server exposes.
    fn list_tools(&self, server: &str) -> Result<Vec<McpToolDescriptor>, String>;

    /// Calls one tool and returns its text content.
    fn call_tool(&self, server: &str, tool: &str, args: Value) -> Result<String, String>;
}

/// Registers every tool of one MCP server as `<server>_<tool>`.
pub fn register_mcp_tools(
    registry: &mut ToolRegistry,
    server: &str,
    client: Arc<dyn McpClient>,
) -> Result<usize, String> {
    let prefix = sanitize(server);
    if prefix.is_empty() {
        return Err("MCP server name must contain a letter or digit".to_owned());
    }
    let tools = client.list_tools(server)?;
    let count = tools.len();
    for descriptor in tools {
        let tool_name = sanitize(&descriptor.name);
        if tool_name.is_empty() {
            continue;
        }
        registry.register(Box::new(McpTool {
            server: server.to_owned(),
            remote: descriptor.name.clone(),
            spec: ToolSpec {
                name: format!("{prefix}_{tool_name}"),
                description: descriptor.description,
                parameters: descriptor.input_schema,
            },
            client: Arc::clone(&client),
        }));
    }
    Ok(count)
}

struct McpTool {
    server: String,
    remote: String,
    spec: ToolSpec,
    client: Arc<dyn McpClient>,
}

impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        match self
            .client
            .call_tool(&self.server, &self.remote, call.args.clone())
        {
            Ok(text) => {
                ToolResult::done(text, json!({ "server": self.server, "tool": self.remote }))
            }
            Err(error) => ToolResult::failed(format!(
                "MCP tool {}/{} failed: {error}",
                self.server, self.remote
            )),
        }
    }
}

/// Lowercase ASCII letters, digits and underscores; every other run collapses.
fn sanitize(value: &str) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    out.trim_matches('_').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permission::{AllowAll, Effect, PermissionGate};
    use std::sync::Mutex;

    struct FakeMcp {
        calls: Mutex<Vec<String>>,
    }

    impl McpClient for FakeMcp {
        fn list_tools(&self, _server: &str) -> Result<Vec<McpToolDescriptor>, String> {
            Ok(vec![McpToolDescriptor {
                name: "read-page".to_owned(),
                description: "Fetch one page".to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"]
                }),
            }])
        }

        fn call_tool(&self, _server: &str, tool: &str, args: Value) -> Result<String, String> {
            self.calls
                .lock()
                .expect("calls")
                .push(format!("{tool}:{args}"));
            Ok("page body".to_owned())
        }
    }

    struct FakeHarness;

    impl ExternalHarness for FakeHarness {
        fn run(&self, request: &TaskRequest) -> Result<TaskOutcome, String> {
            Ok(TaskOutcome {
                scope_id: "s2.1".to_owned(),
                answer: format!("did {}", request.description),
                steps: 3,
                sealed: "final".to_owned(),
            })
        }
    }

    #[test]
    fn task_tool_returns_the_child_scope_and_summary() {
        let tool = TaskTool::new(Arc::new(FakeHarness));
        let call = ToolCall {
            id: "call-task".to_owned(),
            name: "task".to_owned(),
            args: json!({
                "prompt": "find the entry point",
                "subagent_type": "explore",
                "description": "Locate main"
            }),
        };
        let result = tool.execute(&call);
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            result.data.get("childScopeId").and_then(Value::as_str),
            Some("s2.1")
        );
        assert_eq!(result.data.get("steps").and_then(Value::as_u64), Some(3));
    }

    #[test]
    fn an_unknown_subagent_type_is_refused_before_running() {
        let tool = TaskTool::new(Arc::new(FakeHarness));
        let result = tool.execute(&ToolCall {
            id: "call-task".to_owned(),
            name: "task".to_owned(),
            args: json!({ "prompt": "x", "subagent_type": "admin" }),
        });
        assert!(!result.ok);
        assert!(result.summary.contains("subagent_type"));
    }

    #[test]
    fn mcp_tools_register_with_a_prefix_and_dispatch() {
        let client = Arc::new(FakeMcp {
            calls: Mutex::new(Vec::new()),
        });
        let mut registry = ToolRegistry::new();
        let count =
            register_mcp_tools(&mut registry, "web-tools", client.clone()).expect("register");
        assert_eq!(count, 1);
        let specs = registry.specs();
        assert!(specs.iter().any(|spec| spec.name == "web_tools_read_page"));
        let result = registry.execute(&ToolCall {
            id: "call-mcp".to_owned(),
            name: "web_tools_read_page".to_owned(),
            args: json!({ "url": "https://example.com" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(client.calls.lock().expect("calls").len(), 1);
        assert_eq!(
            AllowAll.check(&ToolCall {
                id: "call-mcp".to_owned(),
                name: "web_tools_read_page".to_owned(),
                args: json!({}),
            }),
            Effect::Allow
        );
    }

    #[test]
    fn sanitize_collapses_punctuation() {
        assert_eq!(sanitize("Web Tools!"), "web_tools");
        assert_eq!(sanitize("a--b__c"), "a_b_c");
        assert_eq!(sanitize("###"), "");
    }
}
