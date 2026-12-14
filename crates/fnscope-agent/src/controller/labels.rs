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
        "workspace.setFocus" => {
            let target = arg("target");
            format!(
                "Focus  {}",
                if target.is_empty() { "target" } else { target }
            )
        }
        "workspace.clearFocus" => "Focus  clear".to_owned(),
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

/// Exact, human-readable preview of what an approval would execute.
pub(super) fn describe_permission(call: &ToolCall, limit: usize) -> String {
    let arg = |key: &str| call.args.get(key).and_then(Value::as_str).unwrap_or("");
    let text = match call.name.as_str() {
        "terminal.run" => format!("$ {}", arg("command")),
        "terminal.send" => {
            let session = arg("sessionId");
            let input = arg("text");
            format!("$ send to {session}: {input}")
        }
        "workspace.write_file" => {
            let path = arg("path");
            let content = arg("content");
            let mut preview = format!("Write  {path}\n");
            for line in content.lines().take(8) {
                preview.push_str(&format!("+ {line}\n"));
            }
            if content.lines().count() > 8 {
                preview.push_str("+ ...");
            }
            preview
        }
        "workspace.patch_file" => format!(
            "Patch  {}\n- {}\n+ {}",
            arg("path"),
            arg("find"),
            arg("replace")
        ),
        other => {
            let args = serde_json::to_string_pretty(&call.args).unwrap_or_else(|_| "{}".to_owned());
            format!("{other}\n{args}")
        }
    };
    clip(&text, limit)
}

/// Resources an approval covers, shown as chips beside the preview.
pub(super) fn permission_resources(call: &ToolCall) -> Vec<String> {
    let arg = |key: &str| {
        call.args
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let resource = match call.name.as_str() {
        "terminal.run" | "terminal.send" => arg("command"),
        _ => arg("path"),
    };
    if resource.trim().is_empty() {
        Vec::new()
    } else {
        vec![resource]
    }
}

/// Bounds a preview without splitting a UTF-8 character.
fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "…"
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

/// One short phrase for a call the browser runs after the turn seals.
///
/// Mirrors the action catalog's summaries for `ui.*`; any other deferred call
/// reuses its tool row label. The caller joins these into a real sentence, so a
/// UI-only turn never answers with the old "Deferred workspace actions." line.
pub(super) fn describe_deferred(call: &ToolCall) -> String {
    let arg = |key: &str| {
        call.args
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    match call.name.as_str() {
        "ui.switchView" => {
            let view = arg("view");
            if view.is_empty() {
                "switched the view".to_owned()
            } else {
                format!("switched to the {view} view")
            }
        }
        "ui.selectBlock" | "ui.focusBlock" => {
            let verb = if call.name == "ui.selectBlock" {
                "selected"
            } else {
                "focused"
            };
            let kind = arg("kind");
            let id = arg("id");
            match (kind.is_empty(), id.is_empty()) {
                (false, false) => format!("{verb} {kind} {id}"),
                (false, true) => format!("{verb} a {kind}"),
                _ => format!("{verb} the block"),
            }
        }
        "ui.openDrawer" => {
            let drawer = arg("drawer");
            if drawer.is_empty() {
                "opened the panel".to_owned()
            } else {
                format!("opened the {drawer} drawer")
            }
        }
        "ui.closeDrawer" => "closed the drawer".to_owned(),
        "ui.toggleTerminal" => match call.args.get("open").and_then(Value::as_bool) {
            Some(true) => "opened the terminal".to_owned(),
            Some(false) => "closed the terminal".to_owned(),
            None => "toggled the terminal".to_owned(),
        },
        "ui.captureViewport" => {
            let target = arg("target");
            format!(
                "captured the {} viewport",
                if target.is_empty() { "canvas" } else { target }
            )
        }
        "ui.newProject" => "opened the new project dialog".to_owned(),
        _ => {
            // A permission-deferred server call: its row label already names the
            // action, so reuse it in lower case instead of inventing a verb.
            let label = describe_action(call).replace("  ", " ");
            let mut chars = label.chars();
            match chars.next() {
                Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
                None => "ran the action".to_owned(),
            }
        }
    }
}
