//! Human-readable labels and workspace-mutation detection.

use crate::diagnostics;
use crate::tools::ToolCall;
use serde_json::Value;

/// One concise line for the Thought row: provider reasoning first, then prose.
pub(super) fn thought_summary(reasoning: Option<&str>, text: &str) -> String {
    let source = reasoning
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(text);
    let single = source.split_whitespace().collect::<Vec<_>>().join(" ");
    single.chars().take(800).collect()
}

/// Human-readable status for the active row, written from the actual call.
pub fn describe_action(call: &ToolCall) -> String {
    let arg = |key: &str| call.args.get(key).and_then(Value::as_str).unwrap_or("");
    let nested = |key: &str| call.args.pointer(key).and_then(Value::as_str).unwrap_or("");
    match call.name.as_str() {
        "tools.discover" => {
            let names = call
                .args
                .get("tools")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .take(3)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            format!("Discover  {names}")
        }
        "workspace.write_file" => format!("Write  {}", arg("path")),
        "workspace.patch_file" => format!("Patch  {}", arg("path")),
        "workspace.read_file" => {
            let mut label = format!("Read  {}", arg("path"));
            if let Some(offset) = call.args.get("offset").and_then(Value::as_u64) {
                label.push_str(&format!(" offset={offset}"));
            }
            if let Some(limit) = call.args.get("limit").and_then(Value::as_u64) {
                label.push_str(&format!(" limit={limit}"));
            }
            label
        }
        "workspace.list_dir" => {
            let path = arg("path");
            format!("List  {}", if path.is_empty() { "." } else { path })
        }
        "workspace.scanProject" => "Scan  project".to_owned(),
        "workspace.generateCode" => "Generate  files".to_owned(),
        "workspace.invokeFn" => format!("Invoke  {}", arg("fnId")),
        "workspace.searchFunctions" => {
            let query = arg("query");
            format!("Search  {}", if query.is_empty() { "*" } else { query })
        }
        "workspace.getFunction" => format!("Read  {}", arg("fnId")),
        "blueprint.listSchemas" => "Blueprint  listSchemas".to_owned(),
        "workspace.checkBlueprint" => "Blueprint  check".to_owned(),
        "blueprint.upsertSchema" => {
            let schema = nested("/schema/name");
            format!(
                "Blueprint  upsertSchema {}",
                if schema.is_empty() { "schema" } else { schema }
            )
        }
        "blueprint.upsertDraft" => {
            let draft = nested("/draft/name");
            format!(
                "Blueprint  upsertDraft {}",
                if draft.is_empty() { "draft" } else { draft }
            )
        }
        "blueprint.deleteSchema" => "Blueprint  deleteSchema".to_owned(),
        "blueprint.deleteDraft" => "Blueprint  deleteDraft".to_owned(),
        "blueprint.wireEdge" | "blueprint.upsertEdge" => {
            format!("Blueprint  wireEdge {}", arg("fnId"))
        }
        "terminal.run" => format!("Shell  {}", arg("command")),
        "terminal.send" => "Shell  send".to_owned(),
        "task" => {
            let description = arg("description");
            format!(
                "Task  {}",
                if description.is_empty() {
                    "subtask"
                } else {
                    description
                }
            )
        }
        other => format!("Run  {other}"),
    }
}

/// True when a tool changes the workspace graph, blueprint or files.
pub(super) fn is_workspace_mutation(tool: &str) -> bool {
    if diagnostics::is_mutation(tool) {
        return true;
    }
    matches!(
        tool,
        "blueprint.upsertSchema"
            | "blueprint.deleteSchema"
            | "blueprint.upsertDraft"
            | "blueprint.deleteDraft"
            | "blueprint.wireEdge"
            | "blueprint.upsertEdge"
    )
}

/// Paths a mutation touched, for the UI's refresh event.
pub(super) fn invalidated_paths(call: &ToolCall, data: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(path) = data.get("path").and_then(Value::as_str) {
        paths.push(path.to_owned());
    }
    if let Some(files) = data.get("files").and_then(Value::as_array) {
        paths.extend(files.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if paths.is_empty() {
        if let Some(path) = call.args.get("path").and_then(Value::as_str) {
            paths.push(path.to_owned());
        }
    }
    paths
}
