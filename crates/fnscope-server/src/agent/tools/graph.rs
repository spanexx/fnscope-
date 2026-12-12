//! Graph introspection tools: find functions and read one function record.
//!
//! The agent cannot guess a `fnId`; these tools are the supported way to turn a
//! name or module into the id `workspace.invokeFn` needs.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Searches the stored graph by name, id, module or file.
pub struct SearchFunctionsTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl SearchFunctionsTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for SearchFunctionsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.searchFunctions",
            "Find functions by name, id, module or file. Returns fnId, signature and location.",
            &[("query", "string", false), ("module", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let query = call
            .args
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let module = call
            .args
            .get("module")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let graph = match self.store.load_graph(&self.root) {
            Ok(Some(graph)) => graph,
            Ok(None) => return ToolResult::failed("the project has not been scanned yet"),
            Err(error) => return ToolResult::failed(format!("could not load the graph: {error}")),
        };
        let mut matches = Vec::new();
        for function in &graph.functions {
            if !module.is_empty() && !function.module.to_lowercase().contains(&module) {
                continue;
            }
            if !query.is_empty() {
                let haystacks = [
                    function.name.to_lowercase(),
                    function.id.to_lowercase(),
                    function.module.to_lowercase(),
                    function.file_path.to_lowercase(),
                ];
                if !haystacks.iter().any(|value| value.contains(&query)) {
                    continue;
                }
            }
            matches.push(json!({
                "fnId": function.id,
                "name": function.name,
                "module": function.module,
                "className": function.class_name,
                "filePath": function.file_path,
                "line": function.line,
                "parameters": function.parameters.iter().map(|parameter| json!({
                    "name": parameter.name,
                    "type": parameter.type_,
                    "required": parameter.required,
                })).collect::<Vec<_>>(),
            }));
        }
        matches.truncate(50);
        ToolResult::done(
            format!("{} matching function(s)", matches.len()),
            json!({ "functions": matches }),
        )
    }
}

/// Returns one full function record by id.
pub struct GetFunctionTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl GetFunctionTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for GetFunctionTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.getFunction",
            "Read one full function record (signature, steps, callers) by fnId.",
            &[("fnId", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let fn_id = call
            .args
            .get("fnId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if fn_id.is_empty() {
            return ToolResult::failed("fnId is required");
        }
        let graph = match self.store.load_graph(&self.root) {
            Ok(Some(graph)) => graph,
            Ok(None) => return ToolResult::failed("the project has not been scanned yet"),
            Err(error) => return ToolResult::failed(format!("could not load the graph: {error}")),
        };
        match graph.functions.iter().find(|function| function.id == fn_id) {
            Some(function) => ToolResult::done(
                format!("read {}", function.name),
                serde_json::to_value(function).unwrap_or_else(|_| json!({})),
            ),
            None => ToolResult::failed(format!("unknown fnId: {fn_id}")),
        }
    }
}
