//! Server-owned blueprint mutations and schema listing.
//!
//! These tools remove the last UI-chip dependency from the agent: schemas,
//! drafts and their links are written through the same store the UI reads.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{DraftFnRecord, FnSchemaEdge, SchemaRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Creates or updates one schema from `{ schema }`.
pub struct UpsertSchemaTool {
    root: PathBuf,
    store: Arc<Store>,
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
        // `SchemaRelation` accepts `sourceField` with `field` as a legacy alias,
        // so serde rejects a relation that carries both. Resolve the alias here
        // to keep the failure one actionable line instead of a parse error.
        let mut value = value.clone();
        if let Some(relations) = value.get_mut("relations").and_then(Value::as_array_mut) {
            for (index, relation) in relations.iter_mut().enumerate() {
                let Some(object) = relation.as_object_mut() else {
                    continue;
                };
                let Some(field) = object.get("field").cloned() else {
                    continue;
                };
                let Some(source) = object.get("sourceField").cloned() else {
                    continue;
                };
                if field == source {
                    let _ = object.remove("field");
                } else {
                    return ToolResult::failed(format!(
                        "relations[{index}]: `field` and `sourceField` are the same attribute; pass only `sourceField`"
                    ));
                }
            }
        }
        let schema: SchemaRecord = match serde_json::from_value(value) {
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
    root: PathBuf,
    store: Arc<Store>,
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
            let shape = fnscope_agent::expected_shape("blueprint.upsertDraft", &call.args)
                .unwrap_or(r#"{"draft":{}}"#);
            return ToolResult::failed(format!("missing required field `draft`; expected {shape}"));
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
    root: PathBuf,
    store: Arc<Store>,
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
    root: PathBuf,
    store: Arc<Store>,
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
    root: PathBuf,
    store: Arc<Store>,
    name: &'static str,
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

/// Parses an edge target from `{ targetKind, targetId }`, `targetSchemaId` or `targetDraftId`.
fn edge_target(args: &Value) -> Result<(String, &str), &'static str> {
    let text = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
    };
    let explicit_kind = text("targetKind").to_ascii_lowercase();
    let explicit_id = text("targetId");
    if !explicit_kind.is_empty() || !explicit_id.is_empty() {
        let kind = if explicit_kind.is_empty() {
            "schema".to_owned()
        } else {
            explicit_kind
        };
        if kind != "schema" && kind != "draft" {
            return Err("targetKind must be schema or draft");
        }
        if explicit_id.is_empty() {
            return Err("targetId must not be empty");
        }
        return Ok((kind, explicit_id));
    }
    let draft_id = text("targetDraftId");
    if !draft_id.is_empty() {
        return Ok(("draft".to_owned(), draft_id));
    }
    let schema_id = text("targetSchemaId");
    if !schema_id.is_empty() {
        return Ok(("schema".to_owned(), schema_id));
    }
    Err("targetSchemaId, targetDraftId or targetKind/targetId is required")
}

/// Explains a schema name used where a schema id belongs, naming the real id.
///
/// Returns `None` when `target` is already a known id or matches no name, so
/// callers keep their existing unknown-target behavior.
fn schema_id_hint(target: &str, schemas: &[SchemaRecord]) -> Option<String> {
    if schemas.iter().any(|schema| schema.id == target) {
        return None;
    }
    schemas
        .iter()
        .find(|schema| schema.name.eq_ignore_ascii_case(target))
        .map(|schema| {
            format!(
                "target `{target}` must be a schema id (sch_...). Did you mean {}?",
                schema.id
            )
        })
}

/// Explains a draft name used where a draft id belongs, naming the real id.
fn draft_id_hint(target: &str, drafts: &[DraftFnRecord]) -> Option<String> {
    if drafts.iter().any(|draft| draft.id == target) {
        return None;
    }
    drafts
        .iter()
        .find(|draft| draft.name.eq_ignore_ascii_case(target))
        .map(|draft| {
            format!(
                "target `{target}` must be a draft id (fn_...). Did you mean {}?",
                draft.id
            )
        })
}

/// Runs the deterministic blueprint audit.
pub struct CheckBlueprintTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl CheckBlueprintTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for CheckBlueprintTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.checkBlueprint",
            "Run the deterministic blueprint audit over schemas, drafts and edges.",
            &[],
        )
    }

    fn execute(&self, _call: &ToolCall) -> ToolResult {
        let snapshot = match self.store.blueprint_snapshot(&self.root) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                return ToolResult::failed(format!("could not load the blueprint: {error}"))
            }
        };
        let check = fnscope_core::check_blueprint(&snapshot);
        let summary = format!(
            "{} finding(s) across {} schemas and {} drafts",
            check.findings.len(),
            check.checked.schemas,
            check.checked.drafts
        );
        ToolResult::done(summary, serde_json::to_value(check).unwrap_or(Value::Null))
    }
}

/// Lists every schema in the blueprint, always available to the model.
pub struct ListSchemasTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl ListSchemasTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for ListSchemasTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.listSchemas",
            "List authored schemas with their ids, names, fields and relations.",
            &[],
        )
    }

    fn execute(&self, _call: &ToolCall) -> ToolResult {
        match self.store.list_schemas(&self.root) {
            Ok(schemas) => {
                let summary = format!("{} schema(s)", schemas.len());
                ToolResult::done(summary, json!({ "schemas": schemas }))
            }
            Err(error) => ToolResult::failed(format!("could not list schemas: {error}")),
        }
    }
}

/// Lists every draft in the blueprint for read-after-write parity.
pub struct ListDraftsTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl ListDraftsTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for ListDraftsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.listDrafts",
            "List every function draft with ids, names, kinds, modules, inputs, steps and edges.",
            &[],
        )
    }

    fn execute(&self, _call: &ToolCall) -> ToolResult {
        match self.store.list_drafts(&self.root) {
            Ok(drafts) => {
                let summary = format!("{} draft(s)", drafts.len());
                ToolResult::done(summary, json!({ "drafts": drafts }))
            }
            Err(error) => ToolResult::failed(format!("could not list drafts: {error}")),
        }
    }
}

/// Reads one draft by `fnId` or `draftId`.
pub struct GetDraftTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl GetDraftTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for GetDraftTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.getDraft",
            "Read one function draft by fnId or draftId, including inputs, steps and edges.",
            &[("fnId", "string", false), ("draftId", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let id = ["fnId", "draftId"]
            .iter()
            .find_map(|key| call.args.get(*key).and_then(Value::as_str))
            .map(str::trim)
            .unwrap_or("");
        if id.is_empty() {
            return ToolResult::failed("fnId or draftId is required");
        }
        match self.store.get_draft(&self.root, id) {
            Ok(Some(draft)) => ToolResult::done(
                format!("draft {}", draft.name),
                json!({ "fnId": draft.id, "draft": draft }),
            ),
            Ok(None) => ToolResult::failed(format!("unknown draft: {id}")),
            Err(error) => ToolResult::failed(format!("could not read the draft: {error}")),
        }
    }
}

/// Reads one schema by id for read-after-write parity.
pub struct GetSchemaTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl GetSchemaTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for GetSchemaTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "blueprint.getSchema",
            "Read one schema by schemaId with fields, relations and source fields.",
            &[("schemaId", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let schema_id = call
            .args
            .get("schemaId")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if schema_id.is_empty() {
            return ToolResult::failed("schemaId is required");
        }
        match self.store.get_schema(&self.root, schema_id) {
            Ok(Some(schema)) => ToolResult::done(
                format!("schema {}", schema.name),
                json!({ "schemaId": schema.id, "schema": schema }),
            ),
            Ok(None) => ToolResult::failed(format!("unknown schema: {schema_id}")),
            Err(error) => ToolResult::failed(format!("could not read the schema: {error}")),
        }
    }
}

/// Test helper: a store rooted at `root` with the project registered.
#[cfg(test)]
pub(crate) fn test_store(root: &std::path::Path) -> Arc<Store> {
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let blueprint = fnscope_model::ProjectBlueprint {
        name: "demo".to_owned(),
        language: "Python".to_owned(),
        framework: None,
        database: None,
        notes: None,
    };
    store.create_project(root, &blueprint).expect("project");
    store
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fnscope-blueprint-tool-{stamp}"));
        std::fs::create_dir_all(&dir).expect("temp root");
        dir
    }

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: "call-1".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn a_schema_and_draft_are_created_then_linked() {
        let root = temp_root();
        let store = test_store(&root);
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store));
        let result = schema.execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "name": "Customer",
                "fields": [
                    { "name": "id", "fieldType": "uuid", "required": true },
                    { "name": "email", "fieldType": "string", "required": true }
                ]
            }}),
        ));
        assert!(result.ok, "{}", result.summary);
        let schema_id = result.data["schemaId"]
            .as_str()
            .expect("schema id")
            .to_owned();

        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store));
        let result = draft.execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": {
                "name": "signup",
                "kind": "function",
                "inputs": [{ "name": "email", "fieldType": "string", "required": true }],
                "steps": [{ "title": "Insert the customer", "code": "return email" }],
                "returns": "string"
            }}),
        ));
        assert!(result.ok, "{}", result.summary);
        let fn_id = result.data["fnId"].as_str().expect("fn id").to_owned();

        let edge = EdgeTool::new(root.clone(), Arc::clone(&store));
        let result = edge.execute(&call(
            "blueprint.wireEdge",
            json!({ "fnId": fn_id, "targetSchemaId": schema_id, "kind": "mutates" }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["targetId"], schema_id);
        assert_eq!(result.data["kind"], "mutates");
        assert!(result.data["edgeId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()));

        let saved = store.get_draft(&root, &fn_id).expect("draft").expect("row");
        assert_eq!(saved.steps[0].code, "return email");
        assert_eq!(saved.edges[0].target_id, schema_id);
        assert_eq!(saved.edges[0].target_kind, "schema");

        let listed = ListSchemasTool::new(root.clone(), Arc::clone(&store))
            .execute(&call("blueprint.listSchemas", json!({})));
        assert!(listed.ok);
        assert_eq!(listed.data["schemas"][0]["name"], "Customer");

        let checked = CheckBlueprintTool::new(root.clone(), Arc::clone(&store))
            .execute(&call("workspace.checkBlueprint", json!({})));
        assert!(checked.ok, "{}", checked.summary);
        assert_eq!(checked.data["checked"]["schemas"], 1);

        let deleted = DeleteDraftTool::new(root.clone(), Arc::clone(&store))
            .execute(&call("blueprint.deleteDraft", json!({ "draftId": fn_id })));
        assert!(deleted.ok, "{}", deleted.summary);
        let deleted = DeleteSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.deleteSchema",
            json!({ "schemaId": schema_id }),
        ));
        assert!(deleted.ok, "{}", deleted.summary);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn read_parity_tools_and_source_field_survive_save() {
        let root = temp_root();
        let store = test_store(&root);
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "id": "sch_guest",
                "name": "Guest",
                "fields": [{ "name": "id", "fieldType": "string", "required": true }]
            }}),
        ));
        assert!(schema.ok, "{}", schema.summary);
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "id": "sch_reservation",
                "name": "Reservation",
                "fields": [{ "name": "guestId", "fieldType": "string", "required": true }],
                "relations": [{
                    "kind": "belongsTo",
                    "targetSchemaId": "sch_guest",
                    "sourceField": "guestId",
                    "label": "guest"
                }]
            }}),
        ));
        assert!(schema.ok, "{}", schema.summary);
        let fetched = GetSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.getSchema",
            json!({ "schemaId": "sch_reservation" }),
        ));
        assert!(fetched.ok, "{}", fetched.summary);
        assert_eq!(
            fetched.data["schema"]["relations"][0]["sourceField"],
            "guestId"
        );

        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": {
                "id": "dfn_validate",
                "name": "validateGuestInput",
                "kind": "function",
                "steps": [{ "title": "Validate guest" }]
            }}),
        ));
        assert!(draft.ok, "{}", draft.summary);
        let listed = ListDraftsTool::new(root.clone(), Arc::clone(&store))
            .execute(&call("blueprint.listDrafts", json!({})));
        assert!(listed.ok, "{}", listed.summary);
        assert_eq!(listed.data["drafts"][0]["id"], "dfn_validate");
        assert_eq!(listed.data["drafts"][0]["name"], "validateGuestInput");
        assert_eq!(
            listed.data["drafts"][0]["steps"][0]["title"],
            "Validate guest"
        );
        let one = GetDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.getDraft",
            json!({ "draftId": "dfn_validate" }),
        ));
        assert!(one.ok, "{}", one.summary);
        assert_eq!(one.data["fnId"], "dfn_validate");
        let missing = GetDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.getDraft",
            json!({ "fnId": "dfn_missing" }),
        ));
        assert!(!missing.ok);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn peer_draft_edges_accept_both_target_forms_and_persist() {
        let root = temp_root();
        let store = test_store(&root);
        for id in ["dfn_create", "dfn_validate", "dfn_total"] {
            let result = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
                "blueprint.upsertDraft",
                json!({ "draft": {
                    "id": id,
                    "name": id,
                    "kind": "function",
                    "steps": [{ "title": "Work" }]
                }}),
            ));
            assert!(result.ok, "{}", result.summary);
        }
        let edge = EdgeTool::new(root.clone(), Arc::clone(&store));
        let first = edge.execute(&call(
            "blueprint.wireEdge",
            json!({
                "fnId": "dfn_create",
                "targetKind": "draft",
                "targetId": "dfn_validate",
                "kind": "calls"
            }),
        ));
        assert!(first.ok, "{}", first.summary);
        assert_eq!(first.data["targetKind"], "draft");
        assert_eq!(first.data["targetId"], "dfn_validate");
        let second = edge.execute(&call(
            "blueprint.upsertEdge",
            json!({
                "fnId": "dfn_create",
                "targetDraftId": "dfn_total",
                "kind": "calls"
            }),
        ));
        assert!(second.ok, "{}", second.summary);
        let saved = store
            .get_draft(&root, "dfn_create")
            .expect("draft")
            .expect("row");
        assert_eq!(saved.edges.len(), 2);
        assert!(saved.edges.iter().all(|entry| entry.target_kind == "draft"));
        assert!(saved
            .edges
            .iter()
            .any(|entry| entry.target_id == "dfn_validate"));
        assert!(saved
            .edges
            .iter()
            .any(|entry| entry.target_id == "dfn_total"));
        let missing = edge.execute(&call(
            "blueprint.wireEdge",
            json!({
                "fnId": "dfn_create",
                "targetDraftId": "dfn_missing",
                "kind": "calls"
            }),
        ));
        assert!(!missing.ok);
        assert!(missing.summary.contains("unknown draft"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_referenced_schema_refuses_deletion_with_the_reason() {
        let root = temp_root();
        let store = test_store(&root);
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Target", "fields": [] }}),
        ));
        let schema_id = schema.data["schemaId"].as_str().expect("id").to_owned();
        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": {
                "name": "reader",
                "kind": "function",
                "steps": [{ "title": "Read" }],
                "returns": "string",
                "edges": [{ "targetSchemaId": schema_id, "kind": "reads" }]
            }}),
        ));
        assert!(draft.ok, "{}", draft.summary);
        let result = DeleteSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.deleteSchema",
            json!({ "schemaId": schema_id }),
        ));
        assert!(!result.ok);
        assert!(result.summary.contains("referenced"), "{}", result.summary);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn mutation_echoes_stay_compact() {
        let root = temp_root();
        let store = test_store(&root);
        let schema_tool = UpsertSchemaTool::new(root.clone(), Arc::clone(&store));
        let created = schema_tool.execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "name": "Customer",
                "fields": [
                    { "name": "id", "fieldType": "uuid", "required": true },
                    { "name": "email", "fieldType": "string", "required": true }
                ]
            }}),
        ));
        assert!(created.ok, "{}", created.summary);
        assert_eq!(created.data["status"], "created");
        assert_eq!(created.data["name"], "Customer");
        assert_eq!(created.data["fieldCount"], 2);
        assert_eq!(created.data["relationCount"], 0);
        assert!(created.data.get("schema").is_none());
        let schema_id = created.data["schemaId"].as_str().expect("id").to_owned();

        let updated = schema_tool.execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "id": schema_id,
                "name": "Customer",
                "fields": [{ "name": "id", "fieldType": "uuid", "required": true }]
            }}),
        ));
        assert!(updated.ok, "{}", updated.summary);
        assert_eq!(updated.data["status"], "updated");
        assert_eq!(updated.data["fieldCount"], 1);

        let draft_tool = UpsertDraftTool::new(root.clone(), Arc::clone(&store));
        let created = draft_tool.execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": {
                "name": "signup",
                "kind": "function",
                "steps": [{ "title": "Insert" }, { "title": "Return" }],
                "edges": [{ "targetSchemaId": schema_id, "kind": "mutates" }]
            }}),
        ));
        assert!(created.ok, "{}", created.summary);
        assert_eq!(created.data["status"], "created");
        assert_eq!(created.data["name"], "signup");
        assert_eq!(created.data["stepCount"], 2);
        assert_eq!(created.data["edgeCount"], 1);
        assert!(created.data.get("draft").is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_relation_target_given_as_a_name_fails_with_the_real_id() {
        let root = temp_root();
        let store = test_store(&root);
        let customer = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Customer", "fields": [] }}),
        ));
        assert!(customer.ok, "{}", customer.summary);
        let customer_id = customer.data["schemaId"].as_str().expect("id").to_owned();

        let result = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "name": "Order",
                "fields": [],
                "relations": [{
                    "kind": "belongsTo",
                    "targetSchemaId": "customer",
                    "sourceField": "customerId"
                }]
            }}),
        ));
        assert!(!result.ok);
        assert!(
            result.summary.contains("must be a schema id (sch_...)"),
            "{}",
            result.summary
        );
        assert!(result.summary.contains(&customer_id), "{}", result.summary);
        assert_eq!(store.list_schemas(&root).expect("schemas").len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_edge_target_given_as_a_name_suggests_the_real_id() {
        let root = temp_root();
        let store = test_store(&root);
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Department", "fields": [] }}),
        ));
        assert!(schema.ok, "{}", schema.summary);
        let schema_id = schema.data["schemaId"].as_str().expect("id").to_owned();
        let draft = UpsertDraftTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertDraft",
            json!({ "draft": { "name": "readDepartment", "kind": "function", "steps": [] }}),
        ));
        assert!(draft.ok, "{}", draft.summary);
        let fn_id = draft.data["fnId"].as_str().expect("id").to_owned();
        let edge = EdgeTool::new(root.clone(), Arc::clone(&store));

        let schema_name = edge.execute(&call(
            "blueprint.wireEdge",
            json!({ "fnId": fn_id, "targetSchemaId": "department", "kind": "reads" }),
        ));
        assert!(!schema_name.ok);
        assert!(
            schema_name
                .summary
                .contains("must be a schema id (sch_...)"),
            "{}",
            schema_name.summary
        );
        assert!(
            schema_name.summary.contains(&schema_id),
            "{}",
            schema_name.summary
        );

        let draft_name = edge.execute(&call(
            "blueprint.wireEdge",
            json!({
                "fnId": fn_id,
                "targetKind": "draft",
                "targetId": "readDepartment",
                "kind": "calls"
            }),
        ));
        assert!(!draft_name.ok);
        assert!(
            draft_name.summary.contains("must be a draft id (fn_...)"),
            "{}",
            draft_name.summary
        );
        assert!(
            draft_name.summary.contains(&fn_id),
            "{}",
            draft_name.summary
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_relation_with_both_field_and_source_field_is_resolved_or_rejected() {
        let root = temp_root();
        let store = test_store(&root);
        let target = UpsertSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Guest", "fields": [] }}),
        ));
        assert!(target.ok, "{}", target.summary);
        let target_id = target.data["schemaId"]
            .as_str()
            .expect("target id")
            .to_owned();
        let schema = UpsertSchemaTool::new(root.clone(), Arc::clone(&store));

        // `field` is the legacy alias of `sourceField`: an equal pair collapses
        // to the canonical key instead of failing serde's duplicate rule.
        let same = schema.execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "name": "Reservation",
                "fields": [{ "name": "guestId", "fieldType": "string", "required": true }],
                "relations": [{
                    "kind": "belongsTo",
                    "targetSchemaId": target_id.clone(),
                    "field": "guestId",
                    "sourceField": "guestId"
                }]
            }}),
        ));
        assert!(same.ok, "{}", same.summary);
        let saved = GetSchemaTool::new(root.clone(), Arc::clone(&store)).execute(&call(
            "blueprint.getSchema",
            json!({ "schemaId": same.data["schemaId"].as_str().unwrap_or_default() }),
        ));
        assert!(saved.ok, "{}", saved.summary);
        assert_eq!(
            saved.data["schema"]["relations"][0]["sourceField"],
            "guestId"
        );

        // Two different values for one attribute are ambiguous: refuse before
        // serde reports a duplicate field the model cannot act on.
        let conflict = schema.execute(&call(
            "blueprint.upsertSchema",
            json!({ "schema": {
                "name": "Order",
                "relations": [{
                    "kind": "hasOne",
                    "targetSchemaId": target_id,
                    "field": "guestId",
                    "sourceField": "customerId"
                }]
            }}),
        ));
        assert!(!conflict.ok);
        assert_eq!(
            conflict.summary,
            "relations[0]: `field` and `sourceField` are the same attribute; pass only `sourceField`"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
