//! Progressive tool discovery and the always-available core tools.

use crate::tool_names::resolve_tool_name;
use crate::tools::{ToolRegistry, ToolSpec};
use serde_json::{json, Value};

/// Tools every turn can call without discovery: read-only or control tools.
const CORE_TOOLS: [&str; 39] = [
    "tools.discover",
    "todo_write",
    "flow.run",
    "clock.get",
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
    "wait.for",
    "wait.list",
    "wait.cancel",
    "question.ask",
    "agent.spawn",
    "agent.send",
    "agent.inspect",
    "agent.compact",
    "agent.close",
];

/// Resolves the always-available specs in directory order.
///
/// Code Mode is a closed world: when the registry carries `code.run`, that one
/// tool is the whole model-facing surface and progressive discovery happens
/// inside the script instead.
pub(super) fn core_tools(registry: &ToolRegistry) -> Vec<ToolSpec> {
    if let Some(spec) = registry.spec("code.run") {
        return vec![spec.clone()];
    }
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
    // Alias resolution happens against every registered name, not just the ones
    // already advertised, so a host spelling like `fnscope_upsertDraft` still loads.
    let known_names: Vec<String> = registry
        .specs()
        .iter()
        .map(|spec| spec.name.clone())
        .collect();
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for name in names {
        let Some(canonical) = resolve_tool_name(&name, &known_names) else {
            missing.push(name);
            continue;
        };
        let Some(spec) = registry.spec(&canonical) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn registry_with(names: &[&str]) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        for name in names {
            registry.register_spec(ToolSpec::object(name, "test tool", &[]));
        }
        registry
    }

    #[test]
    fn discover_resolves_canonical_and_mcp_prefixed_names() {
        let registry = registry_with(&["blueprint.upsertSchema", "blueprint.upsertDraft"]);
        let mut advertised = Vec::new();
        let (found, missing) = discover_schemas(
            &registry,
            &json!({
                "tools": [
                    "blueprint.upsertSchema",
                    "fnscope_blueprint_upsertSchema",
                    "fnscope_upsertDraft"
                ]
            }),
            &mut advertised,
        );
        let names: Vec<&str> = found
            .iter()
            .filter_map(|entry| entry.get("name").and_then(Value::as_str))
            .collect();
        assert!(names.contains(&"blueprint.upsertSchema"), "{names:?}");
        assert!(names.contains(&"blueprint.upsertDraft"), "{names:?}");
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn discover_still_reports_unknown_names() {
        let registry = registry_with(&["blueprint.upsertSchema"]);
        let mut advertised = Vec::new();
        let (found, missing) = discover_schemas(
            &registry,
            &json!({ "tools": ["no.such.tool"] }),
            &mut advertised,
        );
        assert!(found.is_empty());
        assert_eq!(missing, vec!["no.such.tool".to_owned()]);
    }

    #[test]
    fn code_run_is_the_only_core_tool_when_it_is_registered() {
        let mut registry = registry_with(&["tools.discover", "todo_write", "code.run", "task"]);
        registry.advertise("code.run");
        let core = core_tools(&registry);
        assert_eq!(core.len(), 1);
        assert_eq!(core[0].name, "code.run");
        // Legacy registries keep the historical directory behavior.
        let legacy = registry_with(&["tools.discover", "todo_write", "task"]);
        let names: Vec<String> = core_tools(&legacy)
            .into_iter()
            .map(|spec| spec.name)
            .collect();
        assert!(names.contains(&"tools.discover".to_owned()));
        assert!(names.contains(&"task".to_owned()));
    }
}
