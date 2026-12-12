//! Tool registry and the action-observation contract.
//!
//! The input schema is advertised to the model and validated at execution. P1
//! ships the registry; adapters live in `fnscope-server`.

use serde_json::{json, Value};

/// One tool advertised to the model.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    /// Stable tool name, e.g. `read_file`.
    pub name: String,
    /// Human/model description.
    pub description: String,
    /// Draft-2020-12-style input schema.
    pub parameters: Value,
}

impl ToolSpec {
    /// Builds a simple object schema from `(name, type, required)` triples.
    pub fn object(name: &str, description: &str, properties: &[(&str, &str, bool)]) -> Self {
        let mut schema = serde_json::Map::new();
        let mut required = Vec::new();
        for (property, kind, is_required) in properties {
            schema.insert((*property).to_owned(), json!({ "type": kind }));
            if *is_required {
                required.push(Value::String((*property).to_owned()));
            }
        }
        Self {
            name: name.to_owned(),
            description: description.to_owned(),
            parameters: json!({
                "type": "object",
                "properties": schema,
                "required": required,
                "additionalProperties": false,
            }),
        }
    }

    /// OpenAI-compatible tool definition.
    pub fn to_openai(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            }
        })
    }
}

/// One model-proposed tool call.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    /// Provider call id, or a deterministic local id in the fenced fallback.
    pub id: String,
    /// Tool name.
    pub name: String,
    /// Raw arguments from the model.
    pub args: Value,
}

/// One tool result; always an observation, never a silent success.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    /// Whether the tool completed its requested effect.
    pub ok: bool,
    /// One-line summary for the scope row.
    pub summary: String,
    /// Structured result for later tools/prompt context.
    pub data: Value,
    /// True when no real execution happened.
    pub simulated: bool,
}

impl ToolResult {
    /// Successful text result.
    pub fn done(summary: impl Into<String>, data: Value) -> Self {
        Self {
            ok: true,
            summary: summary.into(),
            data,
            simulated: false,
        }
    }

    /// Failed result with no side effect.
    pub fn failed(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            data: Value::Null,
            simulated: false,
        }
    }
}

/// One executable tool.
pub trait Tool: Send + Sync {
    /// Schema and description advertised to the model.
    fn spec(&self) -> ToolSpec;

    /// Executes one call. Implementations must be root-contained and total.
    fn execute(&self, call: &ToolCall) -> ToolResult;
}

/// Ordered registry of available tools.
#[derive(Default)]
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers one tool; a later tool with the same name wins.
    pub fn register(&mut self, tool: Box<dyn Tool>) {
        let name = tool.spec().name;
        self.tools.retain(|existing| existing.spec().name != name);
        self.tools.push(tool);
    }

    /// Advertised specs in registration order.
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|tool| tool.spec()).collect()
    }

    /// Executes a known tool, or returns a failed result when it is absent.
    pub fn execute(&self, call: &ToolCall) -> ToolResult {
        match self.tools.iter().find(|tool| tool.spec().name == call.name) {
            Some(tool) => tool.execute(call),
            None => ToolResult::failed(format!("unknown tool: {}", call.name)),
        }
    }

    /// True when the registry advertises this name.
    pub fn contains(&self, name: &str) -> bool {
        self.tools.iter().any(|tool| tool.spec().name == name)
    }

    /// Number of registered tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// True when no tool is registered.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl Tool for Echo {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("echo", "Echo a value", &[("text", "string", true)])
        }

        fn execute(&self, call: &ToolCall) -> ToolResult {
            let text = call.args.get("text").and_then(Value::as_str).unwrap_or("");
            ToolResult::done(format!("echoed {text}"), json!({ "text": text }))
        }
    }

    #[test]
    fn registry_advertises_and_dispatches_tools() {
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(Echo));
        assert_eq!(registry.len(), 1);
        assert!(registry.contains("echo"));
        let spec = &registry.specs()[0];
        assert_eq!(spec.parameters["required"][0], "text");
        assert_eq!(spec.to_openai()["function"]["name"], "echo");

        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "echo".to_owned(),
            args: json!({ "text": "hello" }),
        };
        let result = registry.execute(&call);
        assert!(result.ok);
        assert_eq!(result.summary, "echoed hello");
        assert!(!result.simulated);
    }

    #[test]
    fn unknown_tool_is_a_failed_observation() {
        let registry = ToolRegistry::new();
        let result = registry.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "missing".to_owned(),
            args: json!({}),
        });
        assert!(!result.ok);
        assert!(result.summary.contains("unknown tool"));
    }
}
