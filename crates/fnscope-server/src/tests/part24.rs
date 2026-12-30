use super::*;

#[tokio::test]
async fn plan_route_rejects_unlinked_done_patch_with_actionable_400() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-plan-links-route-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}");

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/goals"),
            Some(json!({
                "title": "Book rooms",
                "intent": "Let guests reserve rooms",
                "constraints": ["No overbooking"]
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);

    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("shared store");
    let schema = match store
        .create_schema(
            &dir.join("demo"),
            &fnscope_model::SchemaRecord {
                id: String::new(),
                name: "Room".to_owned(),
                description: None,
                fields: Vec::new(),
                relations: Vec::new(),
                origin: "authored".to_owned(),
                source_file: None,
            },
        )
        .expect("schema")
    {
        fnscope_store::CreateSchemaOutcome::Created(schema) => schema,
        fnscope_store::CreateSchemaOutcome::Duplicate => panic!("duplicate schema"),
    };

    let planned = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "title": "Planned",
                "patches": [{ "id": "p1", "title": "Work", "status": "in_progress" }]
            })),
        ),
    )
    .await;
    assert_eq!(planned.status(), StatusCode::OK);

    let rejected = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "title": "Unlinked done",
                "patches": [{ "id": "p1", "title": "Work", "status": "done" }]
            })),
        ),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    let error = body_json(rejected).await["error"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(error.contains("schemaIds"), "{error}");
    assert!(error.contains("draftIds"), "{error}");
    assert!(error.contains("blueprint.listSchemas"), "{error}");
    assert!(error.contains("blueprint.listDrafts"), "{error}");
    assert!(error.contains("before setting status: \"done\""), "{error}");

    let linked = call(
        app,
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "title": "Linked done",
                "patches": [{ "id": "p1", "title": "Work", "status": "done", "schemaIds": [schema.id] }]
            })),
        ),
    )
    .await;
    assert_eq!(linked.status(), StatusCode::OK);
}
