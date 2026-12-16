//! Progressive tool discovery and the always-available core tools.

use crate::tools::{ToolRegistry, ToolSpec};
use serde_json::{json, Value};

/// Tools every turn can call without discovery: read-only or control tools.
const CORE_TOOLS: [&str; 29] = [
    "tools.discover",
    "todo_write",
    "flow.run",
    "workspace.searchFunctions",
    "workspace.getFunction",
    "workspace.traceSymbol",
    "workspace.read_file",
    "workspace.list_dir",
    "workspace.setFocus",
    "workspace.clearFocus",
    "blueprint.listSchemas",
    "blueprint.listDrafts",
    "blueprint.getDraft",
    "blueprint.getSchema",
    "app.navigate",
    "app.focus",
    "app.openPanel",
    "app.highlight",
    "app.selectNode",
    "app.setInvokeMode",
    "ui.switchView",
    "ui.selectBlock",
    "ui.focusBlock",
    "ui.openDrawer",
    "ui.closeDrawer",
    "ui.toggleTerminal",
    "ui.captureViewport",
    "ui.newProject",
    "task",
];

/// Resolves the always-available specs in directory order.
pub(super) fn core_tools(registry: &ToolRegistry) -> Vec<ToolSpec> {
    let core: Vec<ToolSpec> = CORE_TOOLS
        .iter()
        .filter_map(|name| registry.spec(name).cloned())
        .collect();
    if core.is_empty() {
        // A registry without the control tools (unit fixtures, older embedding)
        // keeps the historical all-tools behavior.
        registry.specs()
    } else {
        core
    }
}

/// Loads requested schemas into the active turn and returns their descriptors.
pub(super) fn discover_schemas(
    registry: &ToolRegistry,
    args: &Value,
    advertised: &mut Vec<ToolSpec>,
) -> (Vec<Value>, Vec<String>) {
    let mut names: Vec<String> = Vec::new();
    match args.get("tools") {
        Some(Value::Array(items)) => {
            names.extend(items.iter().filter_map(Value::as_str).map(str::to_owned));
        }
        Some(Value::String(name)) => names.push(name.clone()),
        _ => {}
    }
    if let Some(name) = args.get("tool").and_then(Value::as_str) {
        names.push(name.to_owned());
    }
    names.sort();
    names.dedup();
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for name in names {
        let Some(spec) = registry.spec(&name) else {
            missing.push(name);
            continue;
        };
        if !advertised.iter().any(|entry| entry.name == spec.name) {
            advertised.push(spec.clone());
        }
        found.push(json!({
            "name": spec.name,
            "description": spec.description,
            "parameters": spec.parameters,
        }));
    }
    (found, missing)
}
