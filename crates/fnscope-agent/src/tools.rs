//! Tool registry and the action-observation contract.
//!
//! The input schema is advertised to the model and validated at execution. P1
//! ships the registry; adapters live in `fnscope-server`.

use crate::tool::ToolContent;
use crate::tool_names::wire_tool_name;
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

    /// OpenAI-compatible tool definition with a provider-safe function name.
    pub fn to_openai(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": wire_tool_name(&self.name),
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
    /// Optional image/file/text attachments for multimodal observations.
    pub content: Vec<ToolContent>,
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
            content: Vec::new(),
            simulated: false,
        }
    }

    /// Failed result with no side effect.
    pub fn failed(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            data: Value::Null,
            content: Vec::new(),
            simulated: false,
        }
    }

    /// Failed result that still carries output the model must see.
    pub fn failed_with(summary: impl Into<String>, data: Value) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            data,
            content: Vec::new(),
            simulated: false,
        }
    }

    /// Successful result that did not execute the requested code.
    pub fn simulated(summary: impl Into<String>, data: Value) -> Self {
        Self {
            ok: true,
            summary: summary.into(),
            data,
            content: Vec::new(),
            simulated: true,
        }
    }

    /// Attach image/file/text content to the observation.
    pub fn with_content(mut self, content: Vec<ToolContent>) -> Self {
        self.content = content;
        self
    }
}

/// One executable tool.
pub trait Tool: Send + Sync {
    /// Schema and description advertised to the model.
    fn spec(&self) -> ToolSpec;

    /// Executes one call. Implementations must be root-contained and total.
    fn execute(&self, call: &ToolCall) -> ToolResult;
}

/// Recursively validates arguments against the one advertised JSON Schema.
///
/// This intentionally keeps the existing dependency surface: object shape,
/// required keys, nested `properties`/`items`, enums and the common scalar
/// constraints are checked. A malformed nested payload (for example a relation
/// item without `targetSchemaId`) is rejected before a handler runs, so the
/// model receives a structured observation instead of a handler panic or a
/// silent write.
pub fn validate_arguments(spec: &ToolSpec, args: &Value) -> Result<(), String> {
    validate_schema(&spec.parameters, &spec.parameters, args, "")
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

fn path_label(path: &str) -> String {
    if path.is_empty() {
        "arguments".to_owned()
    } else {
        format!("field `{path}`")
    }
}

fn schema_ref<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let name = reference
        .strip_prefix("#/$defs/")
        .or_else(|| reference.strip_prefix("#/definitions/"))?;
    root.get("$defs")
        .or_else(|| root.get("definitions"))
        .and_then(|defs| defs.get(name))
}

fn type_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        _ => true,
    }
}

fn validate_schema(root: &Value, schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    if schema == &Value::Bool(true) || schema.is_null() {
        return Ok(());
    }
    let Some(rule) = schema.as_object() else {
        return Ok(());
    };
    if let Some(reference) = rule.get("$ref").and_then(Value::as_str) {
        if let Some(target) = schema_ref(root, reference) {
            return validate_schema(root, target, value, path);
        }
    }
    if let Some(kind) = rule.get("type") {
        let matches = match kind {
            Value::String(kind) => type_matches(kind, value),
            Value::Array(kinds) => kinds
                .iter()
                .filter_map(Value::as_str)
                .any(|kind| type_matches(kind, value)),
            _ => true,
        };
        if !matches {
            let expected = match kind {
                Value::String(kind) => kind.clone(),
                Value::Array(kinds) => kinds
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" or "),
                _ => "valid".to_owned(),
            };
            return Err(format!("{} must be a {expected}", path_label(path)));
        }
    }
    if let Some(values) = rule.get("enum").and_then(Value::as_array) {
        if !values.contains(value) {
            return Err(format!(
                "{} must be one of {}",
                path_label(path),
                values
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if let Some(constant) = rule.get("const") {
        if value != constant {
            return Err(format!("{} must equal {}", path_label(path), constant));
        }
    }
    if let Some(all) = rule.get("allOf").and_then(Value::as_array) {
        for branch in all {
            validate_schema(root, branch, value, path)?;
        }
    }
    if let Some(any) = rule
        .get("anyOf")
        .or_else(|| rule.get("oneOf"))
        .and_then(Value::as_array)
    {
        if !any
            .iter()
            .any(|branch| validate_schema(root, branch, value, path).is_ok())
        {
            return Err(format!(
                "{} does not match any allowed shape",
                path_label(path)
            ));
        }
    }

    if value.is_object() {
        let object = value.as_object().expect("checked object");
        if let Some(required) = rule.get("required").and_then(Value::as_array) {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    let field = join_path(path, name);
                    return Err(format!("missing required field `{field}`"));
                }
            }
        }
        let properties = rule.get("properties").and_then(Value::as_object);
        for (key, entry) in object {
            let child = join_path(path, key);
            match properties.and_then(|properties| properties.get(key)) {
                Some(child_schema) => validate_schema(root, child_schema, entry, &child)?,
                None => match rule.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        return Err(format!("unexpected field `{child}`"));
                    }
                    Some(extra) if extra.is_object() => {
                        validate_schema(root, extra, entry, &child)?;
                    }
                    _ => {}
                },
            }
        }
    }

    if let Some(items) = value.as_array().and_then(|_| rule.get("items")) {
        if let Some(array) = value.as_array() {
            for (index, entry) in array.iter().enumerate() {
                let child = if path.is_empty() {
                    format!("[{index}]")
                } else {
                    format!("{path}[{index}]")
                };
                validate_schema(root, items, entry, &child)?;
            }
        }
    }
    if let Some(array) = value.as_array() {
        if let Some(min) = rule.get("minItems").and_then(Value::as_u64) {
            if (array.len() as u64) < min {
                return Err(format!(
                    "{} must have at least {min} item(s)",
                    path_label(path)
                ));
            }
        }
    }
    Ok(())
}

/// Ordered registry of available tools lives in `tool.rs`; re-exported here for
/// call sites that historically imported it from `tools`.
pub use crate::tool::ToolRegistry;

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
    fn openai_tool_definitions_use_provider_safe_names() {
        let spec = ToolSpec::object("code.run", "Run a script", &[]);
        assert_eq!(spec.to_openai()["function"]["name"], "code_run");
        let dotted = ToolSpec::object("workspace.read_file", "Read a file", &[]);
        assert_eq!(
            dotted.to_openai()["function"]["name"],
            "workspace_read_file"
        );
        assert_eq!(dotted.name, "workspace.read_file");
    }

    #[test]
    fn argument_validation_reports_the_exact_mismatch() {
        let spec = ToolSpec::object(
            "demo",
            "Demo",
            &[("name", "string", true), ("count", "number", false)],
        );
        assert!(validate_arguments(&spec, &json!({ "name": "ok" })).is_ok());
        assert!(validate_arguments(&spec, &json!({ "name": 3 }))
            .unwrap_err()
            .contains("field `name` must be a string"));
        assert!(validate_arguments(&spec, &json!({}))
            .unwrap_err()
            .contains("missing required field `name`"));
        assert!(
            validate_arguments(&spec, &json!({ "name": "ok", "extra": 1 }))
                .unwrap_err()
                .contains("unexpected field `extra`")
        );
        assert!(validate_arguments(&spec, &json!(["not", "an", "object"])).is_err());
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
        assert!(result.summary.contains("not server-executable"));
    }
}
