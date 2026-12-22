//! Progressive tool discovery and the always-available core tools.

use crate::tool_names::resolve_tool_name;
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

/// Loads requested schemas into the active turn and partitions them against
/// what the model already has.
///
/// Returns the newly loaded schemas, the names that were already advertised
/// (their schemas are deliberately not resent) and the names the registry does
/// not know. Only new specs are appended to `advertised`.
pub(super) fn discover_schemas(
    registry: &ToolRegistry,
    args: &Value,
    advertised: &mut Vec<ToolSpec>,
) -> (Vec<Value>, Vec<String>, Vec<String>) {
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
    let mut entries = Vec::new();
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
        // Several host spellings can resolve to one tool; advertise it once.
        if entries
            .iter()
            .any(|entry: &Value| entry["name"].as_str() == Some(spec.name.as_str()))
        {
            continue;
        }
        entries.push(json!({
            "name": spec.name,
            "description": spec.description,
            "parameters": spec.parameters,
        }));
    }
    let (found, already_loaded) = partition_discovered(&entries, advertised);
    for entry in &found {
        if let Some(name) = entry.get("name").and_then(Value::as_str) {
            if let Some(spec) = registry.spec(name) {
                advertised.push(spec.clone());
            }
        }
    }
    (found, already_loaded, missing)
}

/// Splits discovered schema entries into not-yet-advertised ones and names the
/// model already has. Read-only: the caller updates `advertised`.
pub(super) fn partition_discovered(
    entries: &[Value],
    advertised: &[ToolSpec],
) -> (Vec<Value>, Vec<String>) {
    let mut fresh = Vec::new();
    let mut already_loaded = Vec::new();
    for entry in entries {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        if advertised.iter().any(|spec| spec.name.as_str() == name) {
            already_loaded.push(name.to_owned());
        } else {
            fresh.push(entry.clone());
        }
    }
    (fresh, already_loaded)
}

/// One-line discovery summary that never repeats a schema the model already has.
pub(super) fn discovery_summary(new_count: usize, already_loaded: &[String]) -> String {
    if already_loaded.is_empty() {
        return format!("loaded {new_count} new tool schema(s)");
    }
    if new_count == 0 {
        return format!(
            "already loaded: {} - call them directly",
            already_loaded.join(", ")
        );
    }
    format!(
        "loaded {new_count} new tool schema(s); already loaded: {}",
        already_loaded.join(", ")
    )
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
        let (found, already_loaded, missing) = discover_schemas(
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
        assert_eq!(
            names.len(),
            2,
            "aliases must not duplicate a schema: {names:?}"
        );
        assert!(already_loaded.is_empty(), "{already_loaded:?}");
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(advertised.len(), 2);
    }

    #[test]
    fn discover_still_reports_unknown_names() {
        let registry = registry_with(&["blueprint.upsertSchema"]);
        let mut advertised = Vec::new();
        let (found, already_loaded, missing) = discover_schemas(
            &registry,
            &json!({ "tools": ["no.such.tool"] }),
            &mut advertised,
        );
        assert!(found.is_empty());
        assert!(already_loaded.is_empty());
        assert_eq!(missing, vec!["no.such.tool".to_owned()]);
    }

    #[test]
    fn discover_skips_schemas_that_are_already_advertised() {
        let registry = registry_with(&["blueprint.upsertSchema"]);
        let mut advertised = Vec::new();
        let first = discover_schemas(
            &registry,
            &json!({ "tools": ["blueprint.upsertSchema"] }),
            &mut advertised,
        );
        assert_eq!(first.0.len(), 1);
        assert!(first.1.is_empty());
        assert_eq!(advertised.len(), 1);

        let second = discover_schemas(
            &registry,
            &json!({ "tools": ["blueprint.upsertSchema"] }),
            &mut advertised,
        );
        assert!(second.0.is_empty(), "the schema must not be resent");
        assert_eq!(second.1, vec!["blueprint.upsertSchema".to_owned()]);
        assert_eq!(advertised.len(), 1, "the turn set must not grow twice");
    }

    #[test]
    fn discovery_summary_names_already_loaded_tools_once() {
        assert_eq!(
            discovery_summary(0, &["a".to_owned(), "b".to_owned()]),
            "already loaded: a, b - call them directly"
        );
        assert_eq!(
            discovery_summary(1, &["b".to_owned()]),
            "loaded 1 new tool schema(s); already loaded: b"
        );
        assert_eq!(discovery_summary(1, &[]), "loaded 1 new tool schema(s)");
    }
}
