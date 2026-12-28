use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{DraftFnRecord, FnSchemaEdge, SchemaRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

use super::core::*;
use super::runtime::*;

/// Parses an edge target from `{ targetKind, targetId }`, `targetSchemaId` or `targetDraftId`.
pub(super) fn edge_target(args: &Value) -> Result<(String, &str), &'static str> {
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
pub(super) fn schema_id_hint(target: &str, schemas: &[SchemaRecord]) -> Option<String> {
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
pub(super) fn draft_id_hint(target: &str, drafts: &[DraftFnRecord]) -> Option<String> {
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
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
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

/// Runs the internal five-check Blueprint inspection (read-only triage).
pub struct InspectBlueprintTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl InspectBlueprintTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for InspectBlueprintTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.inspectBlueprint",
            "Run the five deterministic Blueprint triage checks (schema-empty, dangling schema relations and draft edges, unreviewed graph changes, active annotations) and return issues with optional auto-fix patches.",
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
        let unreviewed = self
            .store
            .list_project_changes(&self.root, true, 50)
            .map(|(_, changes)| changes.len())
            .unwrap_or(0);
        let active = self
            .store
            .annotation_counts(&self.root)
            .map(|counts| counts.active)
            .unwrap_or(0);
        let inspection = fnscope_core::inspect_blueprint(&snapshot, unreviewed, active, "project");
        let auto_fixable = inspection
            .issues
            .iter()
            .filter(|issue| issue.auto_fixable)
            .count();
        let summary = format!(
            "{} issue(s): {} auto-fixable, {} need review",
            inspection.issues.len(),
            auto_fixable,
            inspection.issues.len().saturating_sub(auto_fixable)
        );
        ToolResult::done(
            summary,
            serde_json::to_value(inspection).unwrap_or(Value::Null),
        )
    }
}

/// Lists every schema in the blueprint, always available to the model.
pub struct ListSchemasTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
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
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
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
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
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
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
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
