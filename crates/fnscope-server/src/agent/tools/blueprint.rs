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
        let schema: SchemaRecord = match serde_json::from_value(value.clone()) {
            Ok(schema) => schema,
            Err(error) => return ToolResult::failed(format!("invalid schema: {error}")),
        };
        match self.store.upsert_schema(&self.root, &schema) {
            Ok(saved) => {
                let schema_id = saved.id.clone();
                let name = saved.name.clone();
                ToolResult::done(
                    format!("saved schema {name}"),
                    json!({
                        "schemaId": schema_id,
                        "name": name,
                        "schema": saved,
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
            return ToolResult::failed("draft is required");
        };
        let draft: DraftFnRecord = match serde_json::from_value(value.clone()) {
            Ok(draft) => draft,
            Err(error) => return ToolResult::failed(format!("invalid draft: {error}")),
        };
        match self.store.upsert_draft(&self.root, &draft) {
            Ok(saved) => {
                let fn_id = saved.id.clone();
                let name = saved.name.clone();
                ToolResult::done(
                    format!("saved draft {name}"),
                    json!({
                        "fnId": fn_id,
                        "name": name,
                        "draft": saved,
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
                Ok(drafts) => drafts.iter().any(|entry| entry.id == target),
                Err(error) => return ToolResult::failed(format!("could not list drafts: {error}")),
            }
        } else {
            match self.store.list_schemas(&self.root) {
                Ok(schemas) => schemas.iter().any(|schema| schema.id == target),
                Err(error) => {
                    return ToolResult::failed(format!("could not list schemas: {error}"))
                }
            }
        };
        if !target_exists {
            return ToolResult::failed(format!("unknown {target_kind}: {target}"));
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
                    "edge": edge_json(existing),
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
                let edge = saved
                    .edges
                    .iter()
                    .find(|edge| {
                        edge.target_kind == target_kind
                            && edge.target_id == target
                            && edge.kind == kind
                    })
                    .map(edge_json)
                    .unwrap_or(Value::Null);
                ToolResult::done(
                    format!("linked {} to {target_kind} {target}", saved.name),
                    json!({
                        "fnId": saved.id,
                        "name": saved.name,
                        "edge": edge,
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

/// Canonical edge payload returned to the model; legacy aliases stay visible.
fn edge_json(edge: &FnSchemaEdge) -> Value {
    let draft = edge.target_kind == "draft";
    json!({
        "id": edge.id,
        "fnId": edge.fn_id,
        "targetKind": edge.target_kind,
        "targetId": edge.target_id,
        "target": edge.target_id,
        "targetSchemaId": (!draft).then_some(edge.target_id.as_str()),
        "targetDraftId": draft.then_some(edge.target_id.as_str()),
        "kind": edge.kind,
        "label": edge.label,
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
        assert_eq!(result.data["edge"]["target"], schema_id);
        assert_eq!(result.data["edge"]["kind"], "mutates");
        assert!(result.data["edge"]["id"]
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
        assert_eq!(first.data["edge"]["targetKind"], "draft");
        assert_eq!(first.data["edge"]["targetId"], "dfn_validate");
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
}
