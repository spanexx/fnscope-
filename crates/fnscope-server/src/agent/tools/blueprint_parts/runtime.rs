use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{DraftFnRecord, FnSchemaEdge, SchemaRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

use super::core::*;
use super::helpers::*;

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
    use super::super::*;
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
}
