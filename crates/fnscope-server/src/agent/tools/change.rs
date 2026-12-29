//! Native Change Blueprint preview/read tools: guarded implementation flow for agents.

use crate::source_control::preview::{create_preview, PreviewInput};
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// One Change Blueprint tool bound to a project root and store.
pub struct ChangeTool {
    name: &'static str,
    root: PathBuf,
    store: Arc<Store>,
}

impl ChangeTool {
    /// Builds one change tool for the canonical catalog name.
    pub fn new(name: &'static str, root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            name,
            root: root.into(),
            store,
        }
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn text_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

impl Tool for ChangeTool {
    fn spec(&self) -> ToolSpec {
        let (description, parameters) = match self.name {
            "change.list" => (
                "List Change Blueprints with status counts; optional status filter preview, applied, promoted, rejected, stale, all.",
                object(
                    json!({ "status": { "type": "string" } }),
                    &[],
                ),
            ),
            "change.get" => (
                "Read one Change Blueprint with its targeted patches and links.",
                object(
                    json!({ "changeId": { "type": "string" } }),
                    &["changeId"],
                ),
            ),
            _ => (
                "Create a guarded Change Blueprint preview for targeted hunks. Never writes files; link it with strategyId, planId, patchId and annotationIds so a verified apply resolves annotations and the implementation-flow watcher sees the link.",
                object(
                    json!({
                        "title": { "type": "string" },
                        "summary": { "type": "string" },
                        "planId": { "type": "string" },
                        "patchId": { "type": "string" },
                        "strategyId": { "type": "string" },
                        "annotationIds": { "type": "array", "items": { "type": "string" } },
                        "patches": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": { "type": "string" },
                                    "filePath": { "type": "string" },
                                    "baseHash": { "type": "string" },
                                    "startLine": { "type": "number" },
                                    "endLine": { "type": "number" },
                                    "oldText": { "type": "string" },
                                    "replacement": { "type": "string" },
                                    "status": { "type": "string" }
                                },
                                "required": ["filePath", "oldText", "replacement"],
                                "additionalProperties": false
                            }
                        }
                    }),
                    &["title", "patches"],
                ),
            ),
        };
        ToolSpec {
            name: self.name.to_owned(),
            description: description.to_owned(),
            parameters,
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let root = self.root.as_path();
        match self.name {
            "change.list" => {
                let status = text_arg(call, "status");
                match (
                    self.store.list_change_blueprints(root, status.as_deref()),
                    self.store.change_blueprint_counts(root),
                ) {
                    (Ok(changes), Ok(counts)) => ToolResult::done(
                        format!("{} change(s)", changes.len()),
                        json!({ "changeBlueprints": changes, "counts": counts }),
                    ),
                    (Err(error), _) | (_, Err(error)) => {
                        ToolResult::failed(format!("could not list changes: {error}"))
                    }
                }
            }
            "change.get" => {
                let Some(change_id) = text_arg(call, "changeId") else {
                    return ToolResult::failed("changeId is required");
                };
                match self.store.get_change_blueprint(root, &change_id) {
                    Ok(Some(change)) => ToolResult::done(
                        format!("change {} ({})", change.title, change.status),
                        json!({ "change": change }),
                    ),
                    Ok(None) => {
                        ToolResult::failed(format!("unknown change blueprint: {change_id}"))
                    }
                    Err(error) => ToolResult::failed(format!("could not read change: {error}")),
                }
            }
            _ => {
                let input: PreviewInput = match serde_json::from_value(call.args.clone()) {
                    Ok(input) => input,
                    Err(error) => {
                        return ToolResult::failed(format!("invalid change preview: {error}"))
                    }
                };
                let root_text = root.to_string_lossy().into_owned();
                match create_preview(&self.store, &root_text, input) {
                    Ok(change) => ToolResult::done(
                        format!("preview change {} ready for user apply", change.id),
                        json!({ "changeId": change.id, "status": change.status, "change": change }),
                    ),
                    Err(error) => ToolResult::failed(error),
                }
            }
        }
    }
}
