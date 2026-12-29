//! Native tool schemas for the existing fnscope action catalog.
//!
//! These are advertised to the provider so the model does not guess nested payloads.

use fnscope_agent::{
    flow_run_spec, invoke_fn_spec, todo_write_spec, upsert_draft_spec, upsert_schema_spec, ToolSpec,
};
use serde_json::{json, Value};

fn def(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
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

/// Edge-wire arguments accept either legacy target fields or `{ targetKind, targetId }`.
fn object_with_target(properties: Value, _name: &str) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": ["fnId", "kind"],
        "anyOf": [
            { "required": ["targetSchemaId"] },
            { "required": ["targetDraftId"] },
            { "required": ["targetKind", "targetId"] }
        ],
        "additionalProperties": false,
    })
}

/// The full advertised catalog, including server-owned tools added separately.
pub fn tools() -> Vec<ToolSpec> {
    all_tools()
}

/// Static mutating marker for catalog listings.
///
/// Argument-dependent tools are judged conservatively: without a `dryRun: true`
/// argument `workspace.generateCode` counts as mutating.
pub fn is_mutating(name: &str) -> bool {
    crate::agent::opencode::tool_is_mutating(name, &Value::Null)
}

/// Copy-paste example payloads for the core blueprint/plan chain.
///
/// `fnscope tool describe` prints these verbatim. Placeholder ids
/// (`sch_...`, `dfn_...`) are replaced by real ones in the handler tests, so
/// the shapes cannot silently rot.
pub fn example_for(name: &str) -> Option<&'static str> {
    match name {
        "blueprint.upsertSchema" => Some(
            r#"{"schema":{"name":"User","fields":[{"name":"id","fieldType":"string","required":true}]}}"#,
        ),
        "blueprint.upsertDraft" => Some(
            r#"{"draft":{"name":"loadWallet","kind":"function","module":"wallet","inputs":[{"name":"walletId","fieldType":"string","required":true}],"steps":[{"title":"Look up wallet","code":"return db.wallet.findUnique({ where: { id: walletId } });"}]}}"#,
        ),
        "blueprint.wireEdge" => {
            Some(r#"{"fnId":"dfn_...","kind":"reads","targetSchemaId":"sch_..."}"#)
        }
        "plan.upsert" => Some(
            r#"{"title":"Wallet groundwork","patches":[{"title":"Schemas and draft","schemaIds":["sch_..."],"draftIds":["dfn_..."]}]}"#,
        ),
        "goal.proposeEdit" => Some(
            r#"{"title":"Wallet support","intent":"Ship the wallet data model","note":"keeps the goal current"}"#,
        ),
        _ => None,
    }
}

/// Catalog filtered for the current mode. `plan` advertises only read/inspect actions.
pub fn tools_for_mode(mode: &str) -> Vec<ToolSpec> {
    if !crate::agent::mode::is_plan_mode(mode) {
        return all_tools();
    }
    all_tools()
        .into_iter()
        .filter(|spec| {
            matches!(
                spec.name.as_str(),
                "workspace.read_file"
                    | "workspace.list_dir"
                    | "workspace.search_file"
                    | "workspace.delete_temp_file"
                    | "workspace.checkBlueprint"
                    | "workspace.inspectBlueprint"
                    | "workspace.invokeFn"
                    | "flow.run"
                    | "workspace.searchFunctions"
                    | "workspace.getFunction"
                    | "workspace.traceSymbol"
                    | "workspace.setFocus"
                    | "workspace.clearFocus"
                    | "blueprint.listSchemas"
                    | "blueprint.listDrafts"
                    | "blueprint.getDraft"
                    | "blueprint.getSchema"
                    | "tools.discover"
                    | "todo_write"
                    | "terminal.read"
                    | "terminal.open"
                    | "goal.list"
                    | "goal.get"
                    | "skill.list"
                    | "skill.get"
                    | "plan.list"
                    | "plan.get"
                    | "annotation.list"
                    | "annotation.get"
            ) || spec.name.starts_with("ui.")
                || spec.name.starts_with("app.")
                || spec.name == "api.listWorkbench"
        })
        .collect()
}

/// Catalog for annotation turns: read/inspect tools plus annotation replies only.
///
/// This is the hard-block surface for the built-in loop: source writes, schema
/// mutations, shell commands and sub-agent delegation are not registered.
pub fn tools_for_annotation_turn() -> Vec<ToolSpec> {
    all_tools()
        .into_iter()
        .filter(|spec| {
            matches!(
                spec.name.as_str(),
                "workspace.read_file"
                    | "workspace.list_dir"
                    | "workspace.search_file"
                    | "workspace.delete_temp_file"
                    | "workspace.checkBlueprint"
                    | "workspace.inspectBlueprint"
                    | "workspace.searchFunctions"
                    | "workspace.getFunction"
                    | "workspace.traceSymbol"
                    | "workspace.setFocus"
                    | "workspace.clearFocus"
                    | "blueprint.listSchemas"
                    | "blueprint.listDrafts"
                    | "blueprint.getDraft"
                    | "blueprint.getSchema"
                    | "tools.discover"
                    | "todo_write"
                    | "terminal.read"
                    | "goal.list"
                    | "goal.get"
                    | "skill.list"
                    | "skill.get"
                    | "plan.list"
                    | "plan.get"
                    | "annotation.list"
                    | "annotation.get"
                    | "annotation.note"
                    | "annotation.setStatus"
                    | "annotation.markInProgress"
                    | "annotation.reply"
            ) || spec.name.starts_with("ui.")
                || spec.name.starts_with("app.")
        })
        .collect()
}

fn all_tools() -> Vec<ToolSpec> {
    let field = || {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "fieldType": { "type": "string" },
                "required": { "type": "boolean" },
                "constraints": { "type": "object" }
            },
            "required": ["name", "fieldType"],
            "additionalProperties": true
        })
    };
    // Mirrors `fnscope_model::SchemaRelation` so a relation is never a bare object.
    let relation = || {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "kind": { "type": "string" },
                "targetSchemaId": { "type": "string" },
                "sourceField": { "type": "string" },
                "label": { "type": "string" }
            },
            "required": ["kind", "targetSchemaId"],
            "additionalProperties": true
        })
    };
    let draft_input = json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "fieldType": { "type": "string" },
            "required": { "type": "boolean" },
            "default": { "type": "string" }
        },
        "required": ["name", "fieldType"],
        "additionalProperties": true
    });
    let draft_step = json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "detail": { "type": "string" },
            "code": { "type": "string" },
            "language": { "type": "string" }
        },
        "required": ["title"],
        "additionalProperties": true
    });
    let edge = json!({
        "type": "object",
        "properties": {
            "targetSchemaId": { "type": "string" },
            "kind": { "type": "string" },
            "label": { "type": "string" }
        },
        "required": ["targetSchemaId", "kind"],
        "additionalProperties": true
    });
    let mut catalog = vec![
        def(
            "tools.discover",
            "Load the full JSON Schema for named tools into this turn before calling them.",
            object(
                json!({
                    "tools": { "type": "array", "items": { "type": "string" } }
                }),
                &["tools"],
            ),
        ),
        def(
            "todo_write",
            "Replace the task list for this turn. Mark each task pending, in_progress or completed.",
            object(
                json!({
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "title": { "type": "string" },
                                "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] }
                            },
                            "required": ["id", "title", "status"]
                        }
                    }
                }),
                &["tasks"],
            ),
        ),
        def(
            "flow.run",
            "Run an ordered chain of tool/function steps with a shared scratchpad and conditional routing.",
            object(json!({ "steps": { "type": "array", "items": { "type": "object" } } }), &["steps"]),
        ),
        def(
            "ui.switchView",
            "Switch the canvas view.",
            object(
                json!({ "view": { "type": "string", "enum": ["story", "map", "split", "raw", "node"] } }),
                &["view"],
            ),
        ),
        def(
            "ui.selectBlock",
            "Select a function, schema or draft block.",
            object(
                json!({
                    "kind": { "type": "string", "enum": ["function", "schema", "draft"] },
                    "id": { "type": "string" },
                    "additive": { "type": "boolean" }
                }),
                &["kind", "id"],
            ),
        ),
        def(
            "ui.focusBlock",
            "Focus one block without adding to a selection.",
            object(
                json!({
                    "kind": { "type": "string", "enum": ["function", "schema", "draft"] },
                    "id": { "type": "string" }
                }),
                &["kind", "id"],
            ),
        ),
        def(
            "ui.openDrawer",
            "Open the schema, draft, invoke or assistant drawer.",
            object(
                json!({
                    "drawer": { "type": "string", "enum": ["schema", "draft", "invoke", "assistant"] },
                    "id": { "type": "string" },
                    "mode": { "type": "string", "enum": ["create", "edit"] }
                }),
                &["drawer"],
            ),
        ),
        def(
            "ui.closeDrawer",
            "Close the assistant drawer.",
            object(json!({}), &[]),
        ),
        def(
            "ui.toggleTerminal",
            "Open or close the terminal panel.",
            object(json!({ "open": { "type": "boolean" } }), &[]),
        ),
        def(
            "ui.captureViewport",
            "Capture a viewport image for a vision model.",
            object(
                json!({ "target": { "type": "string", "enum": ["canvas", "drawer", "auto"] } }),
                &[],
            ),
        ),
        def(
            "ui.newProject",
            "Open the New Project dialog prefilled with the intended stack.",
            object(
                json!({
                    "name": { "type": "string" },
                    "path": { "type": "string" },
                    "language": { "type": "string" },
                    "framework": { "type": "string" },
                    "database": { "type": "string" },
                    "notes": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "blueprint.upsertSchema",
            "Create or update a schema. Fields use name/fieldType/required/constraints.",
            object(
                json!({
                    "schema": object(
                        json!({
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "description": { "type": "string" },
                            "fields": { "type": "array", "items": field() },
                            "relations": { "type": "array", "items": relation() }
                        }),
                        &["name"],
                    )
                }),
                &["schema"],
            ),
        ),
        def(
            "blueprint.deleteSchema",
            "Delete one schema when nothing references it.",
            object(json!({ "schemaId": { "type": "string" } }), &["schemaId"]),
        ),
        def(
            "blueprint.upsertDraft",
            "Create or update a function draft. Steps carry title/detail and optional code.",
            object(
                json!({
                    "draft": object(
                        json!({
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "kind": { "type": "string" },
                            "module": { "type": "string" },
                            "description": { "type": "string" },
                            "inputs": { "type": "array", "items": draft_input },
                            "steps": { "type": "array", "items": draft_step },
                            "returns": { "type": "string" },
                            "errors": { "type": "array", "items": { "type": "string" } },
                            "edges": { "type": "array", "items": edge }
                        }),
                        &["name", "kind"],
                    )
                }),
                &["draft"],
            ),
        ),
        def(
            "blueprint.deleteDraft",
            "Delete one function draft.",
            object(json!({ "draftId": { "type": "string" } }), &["draftId"]),
        ),
        def(
            "blueprint.wireEdge",
            "Wire a draft function to a schema or peer draft using targetSchemaId, targetDraftId or targetKind/targetId.",
            object_with_target(
                json!({
                    "fnId": { "type": "string" },
                    "targetKind": { "type": "string", "enum": ["schema", "draft"] },
                    "targetId": { "type": "string" },
                    "targetSchemaId": { "type": "string" },
                    "targetDraftId": { "type": "string" },
                    "kind": { "type": "string" },
                    "label": { "type": "string" }
                }),
                "blueprint.wireEdge",
            ),
        ),
        def(
            "blueprint.upsertEdge",
            "Alias of blueprint.wireEdge: wire a draft function to a schema or peer draft.",
            object_with_target(
                json!({
                    "fnId": { "type": "string" },
                    "targetKind": { "type": "string", "enum": ["schema", "draft"] },
                    "targetId": { "type": "string" },
                    "targetSchemaId": { "type": "string" },
                    "targetDraftId": { "type": "string" },
                    "kind": { "type": "string" },
                    "label": { "type": "string" }
                }),
                "blueprint.upsertEdge",
            ),
        ),
        def(
            "blueprint.listSchemas",
            "List authored schemas with their ids, names, fields and relations.",
            object(json!({}), &[]),
        ),
        def(
            "blueprint.listDrafts",
            "List every function draft with ids, names, kinds, modules, inputs, steps and edges.",
            object(json!({}), &[]),
        ),
        def(
            "blueprint.getDraft",
            "Read one function draft by fnId or draftId.",
            object(
                json!({
                    "fnId": { "type": "string" },
                    "draftId": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "blueprint.getSchema",
            "Read one schema by schemaId.",
            object(json!({ "schemaId": { "type": "string" } }), &["schemaId"]),
        ),
        def(
            "goal.list",
            "List every project goal and the active goal/skill pointers.",
            object(json!({}), &[]),
        ),
        def(
            "goal.get",
            "Read one goal (default: the active goal) with its revisions and plans.",
            object(
                json!({
                    "goalId": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "goal.proposeEdit",
            "Propose an edit to the user-owned goal. Only records a proposed revision awaiting user approval.",
            object(
                json!({
                    "goalId": { "type": "string" },
                    "title": { "type": "string" },
                    "intent": { "type": "string" },
                    "constraints": {
                        "anyOf": [
                            { "type": "array", "items": { "type": "string" } },
                            { "type": "string" }
                        ]
                    },
                    "note": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "skill.list",
            "List the builtin and custom planning skills and the active skill.",
            object(json!({}), &[]),
        ),
        def(
            "skill.get",
            "Read one planning skill (default: the active skill) with its instructions.",
            object(
                json!({
                    "skillId": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "plan.list",
            "List saved plans, optionally filtered by goalId.",
            object(
                json!({
                    "goalId": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "plan.get",
            "Read one plan with its ordered patches.",
            object(
                json!({
                    "planId": { "type": "string" }
                }),
                &["planId"],
            ),
        ),
        def(
            "plan.upsert",
            "Create or replace a goal-driven plan. Patches are ordered; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids.",
            object(
                json!({
                    "id": { "type": "string" },
                    "goalId": { "type": "string" },
                    "skillId": { "type": "string" },
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "goalRevision": { "type": "integer" },
                    "patches": {
                        "type": "array",
                        "items": object(
                            json!({
                                "id": { "type": "string" },
                                "title": { "type": "string" },
                                "summary": { "type": "string" },
                                "status": { "type": "string", "enum": ["planned", "in_progress", "done"] },
                                "schemaIds": { "type": "array", "items": { "type": "string" } },
                                "draftIds": { "type": "array", "items": { "type": "string" } },
                                "dependsOn": { "type": "array", "items": { "type": "string" } }
                            }),
                            &["title"],
                        )
                    }
                }),
                &["title", "patches"],
            ),
        ),
        def(
            "plan.delete",
            "Delete one saved plan.",
            object(
                json!({
                    "planId": { "type": "string" }
                }),
                &["planId"],
            ),
        ),
        def(
            "annotation.list",
            "List project annotations with exact status counts; optional status filter open, stale, in_progress, resolved, dismissed, active or all.",
            object(
                json!({
                    "status": { "type": "string", "enum": ["open", "stale", "in_progress", "resolved", "dismissed", "active", "all"] }
                }),
                &[],
            ),
        ),
        def(
            "annotation.get",
            "Read one annotation with its replies and planned proposals.",
            object(
                json!({
                    "annotationId": { "type": "string" }
                }),
                &["annotationId"],
            ),
        ),
        def(
            "annotation.reply",
            "Add a planned proposal reply to an active annotation. Agents cannot resolve, dismiss or edit annotations.",
            object(
                json!({
                    "annotationId": { "type": "string" },
                    "body": { "type": "string" },
                    "changeId": { "type": "string" }
                }),
                &["annotationId", "body"],
            ),
        ),
        def(
            "annotation.note",
            "Create a new open annotation note authored by the assistant for follow-up work, optionally anchored to a draft step, schema field or source line range.",
            object(
                json!({
                    "targetKind": { "type": "string", "enum": ["schema", "draft", "function", "type", "project"] },
                    "targetId": { "type": "string" },
                    "targetName": { "type": "string" },
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "anchor": {
                        "type": "object",
                        "properties": {
                            "afterStep": { "type": "string" },
                            "field": { "type": "string" },
                            "lineRange": {
                                "type": "object",
                                "properties": {
                                    "start": { "type": "integer", "minimum": 1 },
                                    "end": { "type": "integer", "minimum": 1 }
                                },
                                "required": ["start", "end"],
                                "additionalProperties": false
                            }
                        },
                        "additionalProperties": false
                    }
                }),
                &["targetKind", "targetId", "title", "body"],
            ),
        ),
        def(
            "annotation.setStatus",
            "Set one of your own agent-authored annotation notes to open or in_progress. Agents cannot change user annotations or resolve/dismiss notes.",
            object(
                json!({
                    "annotationId": { "type": "string" },
                    "status": { "type": "string", "enum": ["open", "in_progress"] }
                }),
                &["annotationId", "status"],
            ),
        ),
        def(
            "annotation.markInProgress",
            "Mark an agent-authored annotation note you own as in_progress. Agents may only move their own notes between open and in_progress.",
            object(
                json!({
                    "annotationId": { "type": "string" }
                }),
                &["annotationId"],
            ),
        ),
        def(
            "workspace.read_file",
            "Read a UTF-8 text file inside the project or the fnscope-spill temp folder, with line numbers. Use offset and limit to page through large or spilled files.",
            object(
                json!({
                    "path": { "type": "string" },
                    "offset": { "type": "number" },
                    "limit": { "type": "number" }
                }),
                &["path"],
            ),
        ),
        def(
            "workspace.list_dir",
            "List entries in one project directory. A trailing slash marks a directory.",
            object(json!({ "path": { "type": "string" } }), &["path"]),
        ),
        def(
            "workspace.search_file",
            "Search one project or fnscope-spill file for a literal pattern and return matching line numbers with surrounding context lines.",
            object(
                json!({
                    "path": { "type": "string" },
                    "pattern": { "type": "string" },
                    "caseSensitive": { "type": "boolean" },
                    "maxMatches": { "type": "number" }
                }),
                &["path", "pattern"],
            ),
        ),
        def(
            "workspace.delete_temp_file",
            "Delete one temporary spill file inside the fnscope-spill directory after inspecting it.",
            object(json!({ "path": { "type": "string" } }), &["path"]),
        ),
        def(
            "workspace.write_file",
            "Write a UTF-8 file inside the project, then rescan the graph.",
            object(
                json!({
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                }),
                &["path", "content"],
            ),
        ),
        def(
            "workspace.patch_file",
            "Replace one exact fragment in a UTF-8 file, then rescan.",
            object(
                json!({
                    "path": { "type": "string" },
                    "find": { "type": "string" },
                    "replace": { "type": "string" }
                }),
                &["path", "find", "replace"],
            ),
        ),
        def(
            "workspace.searchFunctions",
            "Find functions by name, id, module or file. Returns fnId and signature.",
            object(
                json!({
                    "query": { "type": "string" },
                    "module": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "workspace.getFunction",
            "Read one full function record (signature, steps, callers) by fnId.",
            object(json!({ "fnId": { "type": "string" } }), &["fnId"]),
        ),
        def(
            "workspace.traceSymbol",
            "Trace a symbol across the workspace: export chain, external call sites, indirect registrations and untrusted boundaries.",
            object(
                json!({
                    "symbol": { "type": "string" },
                    "file": { "type": "string" }
                }),
                &["symbol"],
            ),
        ),
        def(
            "app.navigate",
            "Switch the canvas view: story, map, split, raw or node (graph/blueprint alias map, code aliases story, diff aliases split). 'terminal' opens the terminal panel.",
            object(
                json!({ "view": { "type": "string", "enum": [
                    "story", "map", "split", "raw", "node",
                    "graph", "blueprint", "code", "diff", "terminal"
                ] } }),
                &["view"],
            ),
        ),
        def(
            "app.focus",
            "Focus a function, class, file, module or the project.",
            object(
                json!({
                    "kind": { "type": "string", "enum": ["function", "class", "file", "module", "project"] },
                    "target": { "type": "string" }
                }),
                &["target"],
            ),
        ),
        def(
            "app.openPanel",
            "Open or close a workspace panel.",
            object(
                json!({
                    "panel": { "type": "string", "enum": ["assistant", "terminal", "inspector", "diff", "breadcrumbs"] },
                    "open": { "type": "boolean" }
                }),
                &["panel"],
            ),
        ),
        def(
            "app.highlight",
            "Highlight nodes, edges or a source line on the canvas.",
            object(
                json!({
                    "nodeIds": { "type": "array", "items": { "type": "string" } },
                    "edgeIds": { "type": "array", "items": { "type": "string" } },
                    "file": { "type": "string" },
                    "line": { "type": "integer" },
                    "reason": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "app.selectNode",
            "Select one node on the canvas.",
            object(json!({ "nodeId": { "type": "string" } }), &["nodeId"]),
        ),
        def(
            "app.setInvokeMode",
            "Switch the next invoke between simulate and live.",
            object(
                json!({ "mode": { "type": "string", "enum": ["simulate", "live"] } }),
                &["mode"],
            ),
        ),
        def(
            "workspace.setFocus",
            "Isolate one function, class, file, module or project in the workspace and make it the active scope focus.",
            object(
                json!({
                    "kind": { "type": "string", "enum": ["function", "class", "file", "module", "project", "draft", "schema"] },
                    "target": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "workspace.clearFocus",
            "Clear the active workspace focus and return the composer to the project.",
            object(json!({}), &[]),
        ),
        def(
            "workspace.checkBlueprint",
            "Run the blueprint audit.",
            object(json!({}), &[]),
        ),
        def(
            "workspace.inspectBlueprint",
            "Run the five deterministic Blueprint triage checks and return issues with optional auto-fix patches.",
            object(json!({}), &[]),
        ),
        def(
            "workspace.applyFix",
            "Apply a deterministic blueprint fix using the patch returned by the audit.",
            object(json!({ "patch": { "type": "object" } }), &["patch"]),
        ),
        def(
            "workspace.generateCode",
            "Generate files from the blueprint. dryRun defaults to true; set false to write.",
            object(
                json!({
                    "dryRun": { "type": "boolean" },
                    "overwrite": { "type": "boolean" }
                }),
                &[],
            ),
        ),
        def(
            "workspace.scanProject",
            "Rescan the current project root from disk and upsert the graph.",
            object(json!({ "path": { "type": "string" } }), &[]),
        ),
        def(
            "workspace.invokeFn",
            "Invoke one function, or instantiate a class once and run a stateful method sequence; live when a runtime exists, simulated runs are labelled.",
            object(
                json!({
                    "fnId": { "type": "string" },
                    "args": { "type": "object" },
                    "className": { "type": "string" },
                    "receiverArgs": { "type": "object" },
                    "live": { "type": "boolean" },
                    "calls": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "method": { "type": "string" },
                                "args": { "type": "object" }
                            },
                            "required": ["method"],
                            "additionalProperties": false
                        }
                    }
                }),
                &["fnId"],
            ),
        ),
        def(
            "terminal.run",
            "Run a shell command in a visible shared terminal; sessionId keeps cwd/env, background starts a long-running command and returns at once.",
            object(
                json!({
                    "command": { "type": "string" }, "sessionId": { "type": "string" },
                    "timeoutMs": { "type": "number" }, "background": { "type": "boolean" },
                    "cwd": { "type": "string" }
                }),
                &["command"],
            ),
        ),
        def(
            "terminal.send",
            "Send exact input to an existing terminal session.",
            object(
                json!({
                    "sessionId": { "type": "string" },
                    "input": { "type": "string" }
                }),
                &["sessionId", "input"],
            ),
        ),
        def(
            "terminal.read",
            "Read the tail of one terminal session.",
            object(
                json!({
                    "sessionId": { "type": "string" },
                    "lines": { "type": "number" }
                }),
                &["sessionId"],
            ),
        ),
        def(
            "terminal.open",
            "Open the terminal panel.",
            object(json!({}), &[]),
        ),
    ];
    // One typed source for the nested payloads; the hand-written literals above
    // stay as the directory entry only until the remaining tools are migrated.
    catalog.extend(crate::agent::tools::api_workbench::specs());
    for typed in [
        upsert_schema_spec(),
        upsert_draft_spec(),
        todo_write_spec(),
        invoke_fn_spec(),
        flow_run_spec(),
    ] {
        if let Some(entry) = catalog.iter_mut().find(|spec| spec.name == typed.name) {
            *entry = typed;
        }
    }
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::blueprint::{test_store, EdgeTool, UpsertDraftTool, UpsertSchemaTool};
    use crate::agent::tools::goal::GoalTool;
    use fnscope_agent::{Tool, ToolCall};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fnscope-catalog-{stamp}"));
        std::fs::create_dir_all(&dir).expect("temp root");
        dir
    }

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: format!("call-{name}"),
            name: name.to_owned(),
            args,
        }
    }

    fn raw_example(name: &str) -> &'static str {
        example_for(name).unwrap_or_else(|| panic!("missing example for {name}"))
    }

    fn example(name: &str) -> Value {
        serde_json::from_str(raw_example(name)).expect("example JSON")
    }

    #[test]
    fn curated_examples_are_json_objects_for_real_catalog_tools() {
        let catalog = all_tools();
        let mut curated = 0;
        for spec in &catalog {
            if let Some(raw) = example_for(&spec.name) {
                curated += 1;
                let value: Value = serde_json::from_str(raw).expect("example JSON");
                assert!(value.is_object(), "{} must be a JSON object", spec.name);
            }
        }
        assert!(curated >= 5, "expected the core chain curated");
        for name in [
            "blueprint.upsertSchema",
            "blueprint.upsertDraft",
            "blueprint.wireEdge",
            "plan.upsert",
            "goal.proposeEdit",
        ] {
            assert!(example_for(name).is_some(), "{name}");
            assert!(
                catalog.iter().any(|spec| spec.name == name),
                "{name} is not a tool"
            );
        }
    }

    #[test]
    fn plan_mode_catalog_normalizes_spelling_and_excludes_scan() {
        let plan = tools_for_mode(" PLAN\t");
        assert!(plan.iter().any(|spec| spec.name == "workspace.read_file"));
        assert!(!plan.iter().any(|spec| spec.name == "workspace.write_file"));
        assert!(!plan.iter().any(|spec| spec.name == "workspace.scanProject"));
        let build = tools_for_mode(" Build ");
        assert!(build
            .iter()
            .any(|spec| spec.name == "workspace.scanProject"));
    }

    #[test]
    fn mutating_marker_is_argument_aware_and_conservative() {
        assert!(is_mutating("blueprint.upsertSchema"));
        assert!(is_mutating("blueprint.wireEdge"));
        assert!(is_mutating("plan.upsert"));
        assert!(is_mutating("workspace.generateCode"));
        assert!(is_mutating("terminal.run"));
        assert!(is_mutating("annotation.note"));
        assert!(is_mutating("annotation.setStatus"));
        assert!(is_mutating("annotation.markInProgress"));
        assert!(!is_mutating("goal.list"));
        assert!(!is_mutating("skill.get"));
        assert!(!is_mutating("ui.switchView"));
    }

    #[test]
    fn wallet_chain_examples_execute_against_the_real_handlers() {
        let root = temp_root();
        let store = test_store(&root);

        let created = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            example("blueprint.upsertSchema"),
        ));
        assert!(created.ok, "{}", created.summary);
        let schema_id = created.data["schemaId"]
            .as_str()
            .expect("schema id")
            .to_owned();

        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            example("blueprint.upsertDraft"),
        ));
        assert!(draft.ok, "{}", draft.summary);
        let fn_id = draft.data["fnId"].as_str().expect("fn id").to_owned();

        let raw = raw_example("blueprint.wireEdge")
            .replace("sch_...", &schema_id)
            .replace("dfn_...", &fn_id);
        let args: Value = serde_json::from_str(&raw).expect("edge JSON");
        let edge = EdgeTool::new(root.clone(), Arc::clone(&store))
            .execute(&call("blueprint.wireEdge", args));
        assert!(edge.ok, "{}", edge.summary);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn plan_and_goal_examples_execute_against_the_real_handlers() {
        let root = temp_root();
        let store = test_store(&root);
        store
            .create_goal(
                &root,
                "Wallet groundwork",
                "Design the wallet model",
                Vec::new(),
                "test",
            )
            .expect("goal");

        let created = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            example("blueprint.upsertSchema"),
        ));
        assert!(created.ok, "{}", created.summary);
        let schema_id = created.data["schemaId"]
            .as_str()
            .expect("schema id")
            .to_owned();
        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            example("blueprint.upsertDraft"),
        ));
        assert!(draft.ok, "{}", draft.summary);
        let fn_id = draft.data["fnId"].as_str().expect("fn id").to_owned();

        let raw = raw_example("plan.upsert")
            .replace("sch_...", &schema_id)
            .replace("dfn_...", &fn_id);
        let args: Value = serde_json::from_str(&raw).expect("plan JSON");
        let plan = GoalTool::new("plan.upsert", &root, Arc::clone(&store))
            .execute(&call("plan.upsert", args));
        assert!(plan.ok, "{}", plan.summary);

        let proposed = GoalTool::new("goal.proposeEdit", &root, Arc::clone(&store))
            .execute(&call("goal.proposeEdit", example("goal.proposeEdit")));
        assert!(proposed.ok, "{}", proposed.summary);
        let _ = std::fs::remove_dir_all(root);
    }
}
