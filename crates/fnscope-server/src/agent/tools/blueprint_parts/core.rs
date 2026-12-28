use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{DraftFnRecord, FnSchemaEdge, SchemaRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

use super::helpers::*;
use super::runtime::*;

/// Creates or updates one schema from `{ schema }`.
pub struct UpsertSchemaTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl UpsertSchemaTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for UpsertSchemaTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.upsertSchema",
            "Create or update a schema. Fields use name/fieldType/required.",
            &[("schema", "object", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let Some(value) = call.args.get("schema") else {
            return ToolResult::failed("schema is required");
        };
        let schema: SchemaRecord = match serde_json::from_value(value.clone()) {
            Ok(schema) => schema,
            Err(error) => return ToolResult::failed(format!("invalid schema: {error}")),
        };
        // A relation target is an id, never a name: catch the common name typo
        // before the store rejects it with a less actionable message.
        let created = schema.id.trim().is_empty();
        if !schema.relations.is_empty() {
            match self.store.list_schemas(&self.root) {
                Ok(schemas) => {
                    for relation in &schema.relations {
                        if let Some(message) = schema_id_hint(&relation.target_schema_id, &schemas)
                        {
                            return ToolResult::failed(message);
                        }
                    }
                }
                Err(error) => {
                    return ToolResult::failed(format!("could not list schemas: {error}"))
                }
            }
        }
        match self.store.upsert_schema(&self.root, &schema) {
            Ok(saved) => {
                let schema_id = saved.id.clone();
                let name = saved.name.clone();
                let field_count = saved.fields.len();
                let relation_count = saved.relations.len();
                ToolResult::done(
                    format!("saved schema {name}"),
                    json!({
                        "status": if created { "created" } else { "updated" },
                        "schemaId": schema_id,
                        "name": name,
                        "fieldCount": field_count,
                        "relationCount": relation_count,
                    }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not save the schema: {error}")),
        }
    }
}

/// Creates or updates one draft from `{ draft }`.
pub struct UpsertDraftTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl UpsertDraftTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for UpsertDraftTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.upsertDraft",
            "Create or update a function draft. Steps carry title/detail and optional code.",
            &[("draft", "object", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let Some(value) = call.args.get("draft") else {
            return ToolResult::failed("draft is required");
        };
        let draft: DraftFnRecord = match serde_json::from_value(value.clone()) {
            Ok(draft) => draft,
            Err(error) => return ToolResult::failed(format!("invalid draft: {error}")),
        };
        let created = draft.id.trim().is_empty();
        match self.store.upsert_draft(&self.root, &draft) {
            Ok(saved) => {
                let fn_id = saved.id.clone();
                let name = saved.name.clone();
                let step_count = saved.steps.len();
                let edge_count = saved.edges.len();
                ToolResult::done(
                    format!("saved draft {name}"),
                    json!({
                        "status": if created { "created" } else { "updated" },
                        "fnId": fn_id,
                        "name": name,
                        "stepCount": step_count,
                        "edgeCount": edge_count,
                    }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not save the draft: {error}")),
        }
    }
}

/// Deletes one schema when nothing references it.
pub struct DeleteSchemaTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl DeleteSchemaTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for DeleteSchemaTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.deleteSchema",
            "Delete one schema when nothing references it.",
            &[("schemaId", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let schema_id = call
            .args
            .get("schemaId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if schema_id.is_empty() {
            return ToolResult::failed("schemaId is required");
        }
        match self.store.delete_schema(&self.root, schema_id) {
            Ok(fnscope_store::DeleteSchemaOutcome::Deleted(schema)) => ToolResult::done(
                format!("deleted schema {}", schema.name),
                json!({ "schemaId": schema.id }),
            ),
            Ok(fnscope_store::DeleteSchemaOutcome::NotFound) => {
                ToolResult::failed(format!("unknown schema: {schema_id}"))
            }
            Ok(fnscope_store::DeleteSchemaOutcome::Referenced { schemas, drafts }) => {
                let schema_names = schemas
                    .iter()
                    .map(|entry| entry.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                let draft_names = drafts
                    .iter()
                    .map(|entry| entry.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                ToolResult::failed(format!(
                    "schema is referenced by schemas [{schema_names}] and drafts [{draft_names}]"
                ))
            }
            Err(error) => ToolResult::failed(format!("could not delete the schema: {error}")),
        }
    }
}

/// Deletes one draft.
pub struct DeleteDraftTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl DeleteDraftTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for DeleteDraftTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.deleteDraft",
            "Delete one function draft.",
            &[("draftId", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let draft_id = call
            .args
            .get("draftId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if draft_id.is_empty() {
            return ToolResult::failed("draftId is required");
        }
        match self.store.delete_draft(&self.root, draft_id) {
            Ok(fnscope_store::DeleteDraftOutcome::Deleted(draft)) => ToolResult::done(
                format!("deleted draft {}", draft.name),
                json!({ "fnId": draft.id }),
            ),
            Ok(fnscope_store::DeleteDraftOutcome::NotFound) => {
                ToolResult::failed(format!("unknown draft: {draft_id}"))
            }
            Err(error) => ToolResult::failed(format!("could not delete the draft: {error}")),
        }
    }
}

/// Links one draft to one schema. Registered as both the catalog name
/// `blueprint.wireEdge` and the spec name `blueprint.upsertEdge`.
pub struct EdgeTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) name: &'static str,
}

impl EdgeTool {
    /// Builds the edge tool under the catalog name.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
            name: "blueprint.wireEdge",
        }
    }

    /// Builds the same tool under the spec alias.
    pub fn upsert_alias(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
            name: "blueprint.upsertEdge",
        }
    }
}

impl Tool for EdgeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            self.name,
            "Wire a draft function to a schema or peer draft.",
            &[
                ("fnId", "string", true),
                ("targetKind", "string", false),
                ("targetId", "string", false),
                ("targetSchemaId", "string", false),
                ("targetDraftId", "string", false),
                ("kind", "string", true),
                ("label", "string", false),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let fn_id = call
            .args
            .get("fnId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let (target_kind, target) = match edge_target(&call.args) {
            Ok(value) => value,
            Err(message) => return ToolResult::failed(message),
        };
        let kind = call
            .args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if fn_id.is_empty() || target.is_empty() || kind.is_empty() {
            return ToolResult::failed("fnId, target and kind are required");
        }
        let mut draft = match self.store.get_draft(&self.root, fn_id) {
            Ok(Some(draft)) => draft,
            Ok(None) => return ToolResult::failed(format!("unknown draft: {fn_id}")),
            Err(error) => return ToolResult::failed(format!("could not load the draft: {error}")),
        };
        let target_exists = if target_kind == "draft" {
            match self.store.list_drafts(&self.root) {
                Ok(drafts) => {
                    if let Some(message) = draft_id_hint(target, &drafts) {
                        return ToolResult::failed(message);
                    }
                    drafts.iter().any(|entry| entry.id == target)
                }
                Err(error) => return ToolResult::failed(format!("could not list drafts: {error}")),
            }
        } else {
            match self.store.list_schemas(&self.root) {
                Ok(schemas) => {
                    if let Some(message) = schema_id_hint(target, &schemas) {
                        return ToolResult::failed(message);
                    }
                    schemas.iter().any(|schema| schema.id == target)
                }
                Err(error) => {
                    return ToolResult::failed(format!("could not list schemas: {error}"))
                }
            }
        };
        if !target_exists {
            let expected = if target_kind == "draft" {
                "fn_..."
            } else {
                "sch_..."
            };
            return ToolResult::failed(format!(
                "unknown {target_kind}: {target} (expected a {target_kind} id like {expected})"
            ));
        }
        if draft.edges.iter().any(|edge| {
            edge.target_kind == target_kind && edge.target_id == target && edge.kind == kind
        }) {
            let existing = draft
                .edges
                .iter()
                .find(|edge| {
                    edge.target_kind == target_kind && edge.target_id == target && edge.kind == kind
                })
                .expect("edge exists");
            return ToolResult::done(
                "the edge already exists",
                json!({
                    "fnId": fn_id,
                    "name": draft.name,
                    "edgeId": existing.id,
                    "targetKind": existing.target_kind,
                    "targetId": existing.target_id,
                    "kind": existing.kind,
                }),
            );
        }
        draft.edges.push(FnSchemaEdge {
            id: String::new(),
            fn_id: fn_id.to_owned(),
            target_kind: target_kind.clone(),
            target_id: target.to_owned(),
            kind: kind.to_owned(),
            label: call
                .args
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
        match self.store.upsert_draft(&self.root, &draft) {
            Ok(saved) => {
                let existing = saved.edges.iter().find(|edge| {
                    edge.target_kind == target_kind && edge.target_id == target && edge.kind == kind
                });
                let (edge_id, edge_target_kind, edge_target_id, edge_kind) = match existing {
                    Some(edge) => (
                        edge.id.clone(),
                        edge.target_kind.clone(),
                        edge.target_id.clone(),
                        edge.kind.clone(),
                    ),
                    None => (
                        String::new(),
                        target_kind.clone(),
                        target.to_owned(),
                        kind.to_owned(),
                    ),
                };
                ToolResult::done(
                    format!("linked {} to {target_kind} {target}", saved.name),
                    json!({
                        "fnId": saved.id,
                        "name": saved.name,
                        "edgeId": edge_id,
                        "targetKind": edge_target_kind,
                        "targetId": edge_target_id,
                        "kind": edge_kind,
                    }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not save the edge: {error}")),
        }
    }
}
