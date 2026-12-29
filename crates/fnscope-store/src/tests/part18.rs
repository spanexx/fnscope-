use super::*;

fn schema_with_fields(name: &str, fields: Vec<SchemaField>) -> SchemaRecord {
    SchemaRecord {
        id: String::new(),
        name: name.to_owned(),
        description: None,
        fields,
        relations: Vec::new(),
        origin: "authored".to_owned(),
        source_file: None,
    }
}

fn draft_record(name: &str) -> DraftFnRecord {
    DraftFnRecord {
        id: String::new(),
        kind: "function".to_owned(),
        name: name.to_owned(),
        module: None,
        description: None,
        inputs: Vec::new(),
        steps: vec![DraftFnStep {
            id: String::new(),
            title: "compute".to_owned(),
            detail: String::new(),
            code: String::new(),
            language: String::new(),
        }],
        returns: String::new(),
        errors: Vec::new(),
        edges: Vec::new(),
    }
}

#[test]
fn source_control_records_blueprint_schema_and_draft_artifacts_and_reviews_them() {
    let dir = TestDir::new("source-control-artifacts");
    let root = dir.path().join("project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");

    let after_project = store
        .list_source_control_artifacts(&root, 50)
        .expect("list artifacts");
    assert!(
        after_project
            .iter()
            .any(|row| row.kind == "blueprint" && row.change_kind == "added"),
        "creating a project must record its blueprint"
    );

    let created = store
        .create_schema(
            &root,
            &schema_with_fields(
                "Order",
                vec![SchemaField {
                    id: String::new(),
                    name: "id".to_owned(),
                    field_type: "string".to_owned(),
                    required: true,
                    constraints: BTreeMap::new(),
                }],
            ),
        )
        .expect("create schema");
    let CreateSchemaOutcome::Created(schema) = created else {
        panic!("schema must be created");
    };
    let mut updated_schema = schema_with_fields(
        "Order",
        vec![
            SchemaField {
                id: "field_id".to_owned(),
                name: "id".to_owned(),
                field_type: "string".to_owned(),
                required: true,
                constraints: BTreeMap::new(),
            },
            SchemaField {
                id: "field_total".to_owned(),
                name: "total".to_owned(),
                field_type: "number".to_owned(),
                required: false,
                constraints: BTreeMap::new(),
            },
        ],
    );
    updated_schema.id = schema.id.clone();
    let updated = store
        .upsert_schema(&root, &updated_schema)
        .expect("update schema");
    let _ = updated;
    let draft = store
        .create_draft(&root, &draft_record("process_order"))
        .expect("create draft");
    assert!(matches!(draft, CreateDraftOutcome::Created(_)));

    let artifacts = store
        .list_source_control_artifacts(&root, 50)
        .expect("list artifacts");
    let schema_added = artifacts
        .iter()
        .find(|row| row.kind == "schema" && row.change_kind == "added")
        .expect("schema added row");
    assert!(schema_added.title.contains("Order"));
    assert!(schema_added
        .diff_text
        .as_deref()
        .unwrap_or("")
        .contains("field id"));
    let schema_modified = artifacts
        .iter()
        .find(|row| row.kind == "schema" && row.change_kind == "modified")
        .expect("schema modified row");
    assert_eq!(schema_modified.subtitle, "field added");
    assert!(schema_modified
        .diff_text
        .as_deref()
        .unwrap_or("")
        .contains("+field total"));
    let draft_row = artifacts
        .iter()
        .find(|row| row.kind == "draft" && row.title.contains("process_order"))
        .expect("draft row");
    assert_eq!(draft_row.change_kind, "added");
    assert!(draft_row
        .diff_text
        .as_deref()
        .unwrap_or("")
        .contains("step compute"));

    let reviewed = store
        .mark_source_control_artifacts_reviewed(&root, Some(&[draft_row.id.clone()]))
        .expect("review draft");
    assert_eq!(reviewed, 1);
    let after_review = store
        .list_source_control_artifacts(&root, 50)
        .expect("list after review");
    let draft_after = after_review
        .iter()
        .find(|row| row.id == draft_row.id)
        .expect("draft row kept");
    assert!(draft_after.reviewed_at.is_some());
    store.forget(&root).expect("forget project");
    assert!(store
        .list_source_control_artifacts(&root, 50)
        .expect("list after forget")
        .is_empty());
    let _ = schema;
}
