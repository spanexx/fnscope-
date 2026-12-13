//! Focus tools: turn a name the user said out loud into one workspace target.
//!
//! The server owns resolution because only it can see the scanned graph, the
//! blueprint and the files at once; the UI only applies the resolved record.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_core::{resolve_boundary, ScopeBoundary, ScopeLevel};
use fnscope_model::BlueprintSnapshot;
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Directories that never contain a user-facing focus target.
const SKIP_DIRS: [&str; 9] = [
    ".git",
    ".fnscope",
    "node_modules",
    "target",
    "dist",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
];

/// Resolves a function, draft, schema or file and reports it as the focus.
pub struct SetFocusTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl SetFocusTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for SetFocusTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.setFocus",
            "Isolate one function, class, file, module or project (or a draft/schema) and make it the active focus.",
            &[("kind", "string", false), ("target", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let target = call
            .args
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let requested = call
            .args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if target.is_empty() && requested != "project" {
            return ToolResult::failed("target is required");
        }
        if let Some(level) = ScopeLevel::parse(&requested) {
            if matches!(
                level,
                ScopeLevel::Class | ScopeLevel::Module | ScopeLevel::Project
            ) {
                return self.boundary_focus(level, target);
            }
        }
        let needle = target.to_ascii_lowercase();

        if requested.is_empty() || requested == "function" {
            if let Some(found) = self.find_function(&needle) {
                return ok(found);
            }
        }
        if requested.is_empty() || requested == "draft" || requested == "schema" {
            let snapshot = match self.store.blueprint_snapshot(&self.root) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    return ToolResult::failed(format!("could not read the blueprint: {error}"))
                }
            };
            if requested.is_empty() || requested == "draft" {
                if let Some(found) = find_draft(&snapshot, &needle) {
                    return ok(found);
                }
            }
            if requested.is_empty() || requested == "schema" {
                if let Some(found) = find_schema(&snapshot, &needle) {
                    return ok(found);
                }
            }
        }
        if requested.is_empty() || requested == "file" {
            if let Some(found) = find_file(&self.root, &needle) {
                return ok(found);
            }
        }
        ToolResult::failed(format!(
            "no {requested} matches \"{target}\" in this workspace"
        ))
    }
}

impl SetFocusTool {
    /// Resolves a class, file, module or project boundary and reports its counts.
    fn boundary_focus(&self, level: ScopeLevel, target: &str) -> ToolResult {
        let Some(graph) = self.store.load_graph(&self.root).ok().flatten() else {
            return ToolResult::failed("scan this project before focusing a scope boundary");
        };
        match resolve_boundary(&graph, level, target) {
            Ok(boundary) => ok(boundary_value(&boundary)),
            Err(message) => ToolResult::failed(message),
        }
    }

    fn find_function(&self, needle: &str) -> Option<Value> {
        let graph = self.store.load_graph(&self.root).ok().flatten()?;
        let mut best: Option<(usize, &fnscope_model::FnRecord)> = None;
        for function in &graph.functions {
            let id = function.id.to_ascii_lowercase();
            let name = function.name.to_ascii_lowercase();
            let score = if id == needle || name == needle {
                0
            } else if name.contains(needle) || id.contains(needle) {
                1
            } else if function.file_path.to_ascii_lowercase().contains(needle) {
                2
            } else {
                continue;
            };
            if best.map(|(current, _)| score < current).unwrap_or(true) {
                best = Some((score, function));
            }
        }
        best.map(|(_, function)| {
            json!({
                "kind": "function",
                "id": function.id,
                "name": function.name,
                "file": function.file_path,
                "path": function.file_path,
                "level": "function",
            })
        })
    }
}

/// Clears the current focus; the UI returns to the project selection.
pub struct ClearFocusTool;

impl Tool for ClearFocusTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.clearFocus",
            "Clear the active workspace focus.",
            &[],
        )
    }

    fn execute(&self, _call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "focus cleared",
            json!({ "kind": "none", "id": "", "name": "" }),
        )
    }
}

fn ok(found: Value) -> ToolResult {
    let kind = found
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("target")
        .to_owned();
    let name = found
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    ToolResult::done(format!("focused {kind} {name}"), found)
}

/// Uniform focus payload for every boundary level; the UI reads the counts.
fn boundary_value(boundary: &ScopeBoundary) -> Value {
    json!({
        "kind": boundary.level.as_str(),
        "id": boundary.id,
        "name": boundary.name,
        "file": if boundary.path.is_empty() {
            Value::Null
        } else {
            Value::String(boundary.path.clone())
        },
        "path": boundary.path,
        "level": boundary.level.as_str(),
        "internalNodes": boundary.internal_count(),
        "internalEdges": boundary.internal_edges.len(),
        "inboundPins": boundary.inbound.len(),
        "outboundPins": boundary.outbound.len(),
    })
}

fn find_draft(snapshot: &BlueprintSnapshot, needle: &str) -> Option<Value> {
    snapshot
        .drafts
        .iter()
        .find(|draft| {
            draft.id.to_ascii_lowercase() == needle || draft.name.to_ascii_lowercase() == needle
        })
        .or_else(|| {
            snapshot.drafts.iter().find(|draft| {
                draft.name.to_ascii_lowercase().contains(needle)
                    || draft.id.to_ascii_lowercase().contains(needle)
            })
        })
        .map(|draft| {
            json!({
                "kind": "draft",
                "id": draft.id,
                "name": draft.name,
                "file": Value::Null,
            })
        })
}

fn find_schema(snapshot: &BlueprintSnapshot, needle: &str) -> Option<Value> {
    snapshot
        .schemas
        .iter()
        .find(|schema| {
            schema.id.to_ascii_lowercase() == needle || schema.name.to_ascii_lowercase() == needle
        })
        .or_else(|| {
            snapshot.schemas.iter().find(|schema| {
                schema.name.to_ascii_lowercase().contains(needle)
                    || schema.id.to_ascii_lowercase().contains(needle)
            })
        })
        .map(|schema| {
            json!({
                "kind": "schema",
                "id": schema.id,
                "name": schema.name,
                "file": schema.source_file.clone(),
            })
        })
}

/// Searches the project tree for a path or basename match.
fn find_file(root: &Path, needle: &str) -> Option<Value> {
    let mut matches: Vec<String> = Vec::new();
    walk(root, root, 0, &mut matches, 4_000);
    let mut best: Option<(usize, &String)> = None;
    for candidate in &matches {
        let lower = candidate.to_ascii_lowercase();
        let score = if lower == needle || lower.ends_with(&format!("/{needle}")) {
            0
        } else if lower.contains(needle) {
            1
        } else {
            continue;
        };
        if best.map(|(current, _)| score < current).unwrap_or(true) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, path)| {
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        json!({
            "kind": "file",
            "id": path,
            "name": name,
            "file": path,
            "path": path,
            "level": "file",
        })
    })
}

/// Collects relative file paths with a depth and entry budget.
fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>, budget: usize) {
    if depth > 6 || out.len() >= budget {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    paths.sort();
    for path in paths {
        if out.len() >= budget {
            return;
        }
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if path.is_dir() {
            if SKIP_DIRS.contains(&name) || name.starts_with('.') {
                continue;
            }
            walk(root, &path, depth + 1, out, budget);
            continue;
        }
        if let Ok(relative) = path.strip_prefix(root) {
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::blueprint::{test_store, UpsertDraftTool, UpsertSchemaTool};

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: "call-1".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    fn project() -> (PathBuf, Arc<Store>) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-focus-{stamp}"));
        std::fs::create_dir_all(root.join("app/orders")).expect("root");
        std::fs::write(
            root.join("app/orders/create_order.py"),
            "def create_order(email, amount):\n    return {'email': email, 'amount': amount}\n\n\nclass OrderService:\n    def charge(self, amount):\n        return amount > 0\n",
        )
        .expect("write");
        let store = test_store(&root);
        let options = fnscope_core::ScanOptions {
            target_dir: root.clone(),
            ..fnscope_core::ScanOptions::default()
        };
        let (graph, _) = fnscope_core::scan(
            &options,
            &root.join(".fnscope"),
            "2026-12-13T00:00:00Z".to_owned(),
        )
        .expect("scan");
        store
            .upsert_graph(&root, &root.to_string_lossy(), "Focus", "", &graph)
            .expect("graph");
        UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Order", "fields": [] } }),
        ));
        UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": { "name": "process_order", "kind": "function" } }),
        ));
        (root, store)
    }

    #[test]
    fn set_focus_resolves_functions_drafts_schemas_and_files() {
        let (root, store) = project();
        let tool = SetFocusTool::new(root.clone(), Arc::clone(&store));
        let function = tool.execute(&call(
            "workspace.setFocus",
            json!({ "target": "create_order" }),
        ));
        assert!(function.ok, "{}", function.summary);
        assert_eq!(function.data["kind"], "function");
        assert_eq!(function.data["name"], "create_order");
        assert_eq!(function.data["file"], "app/orders/create_order.py");

        let draft = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "draft", "target": "process_order" }),
        ));
        assert!(draft.ok, "{}", draft.summary);
        assert_eq!(draft.data["kind"], "draft");

        let schema = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "schema", "target": "Order" }),
        ));
        assert!(schema.ok, "{}", schema.summary);
        assert_eq!(schema.data["kind"], "schema");

        let file = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "file", "target": "create_order.py" }),
        ));
        assert!(file.ok, "{}", file.summary);
        assert_eq!(file.data["id"], "app/orders/create_order.py");
        assert_eq!(file.data["level"], "file");

        let class = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "class", "target": "OrderService" }),
        ));
        assert!(class.ok, "{}", class.summary);
        assert_eq!(class.data["kind"], "class");
        assert_eq!(class.data["name"], "OrderService");
        assert!(class.data["internalNodes"].as_u64().unwrap_or(0) >= 1);

        let module = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "module", "target": "app/orders" }),
        ));
        assert!(module.ok, "{}", module.summary);
        assert_eq!(module.data["kind"], "module");
        assert!(module.data["internalNodes"].as_u64().unwrap_or(0) >= 2);

        let project = tool.execute(&call(
            "workspace.setFocus",
            json!({ "kind": "project", "target": "" }),
        ));
        assert!(project.ok, "{}", project.summary);
        assert_eq!(project.data["kind"], "project");
        assert!(project.data["internalNodes"].as_u64().unwrap_or(0) >= 2);

        assert!(
            !tool
                .execute(&call(
                    "workspace.setFocus",
                    json!({ "target": "does_not_exist" })
                ))
                .ok
        );
        let cleared = ClearFocusTool.execute(&call("workspace.clearFocus", json!({})));
        assert!(cleared.ok);
        assert_eq!(cleared.data["kind"], "none");
        let _ = std::fs::remove_dir_all(root);
    }
}
