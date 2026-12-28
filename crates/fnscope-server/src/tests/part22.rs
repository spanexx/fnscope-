use super::*;

#[tokio::test]
async fn refresh_from_store_keeps_existing_scope_ids_for_single_store_projects() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-scope-stability-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db = dir.join("fnscope.db");
    let store = fnscope_store::Store::open(&db).expect("store");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).expect("project dir");
    let graph = fnscope_model::FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-28T00:00:00Z".to_owned(),
        root_dir: ".".to_owned(),
        functions: Vec::new(),
    };
    let summary = store
        .upsert_graph(&project, "project", "Default", "", &graph)
        .expect("upsert");
    let config = workspace::WorkspaceConfig::single_store_labeled(
        db.clone(),
        summary.root.clone(),
        project.clone(),
        "127.0.0.1:0".parse().expect("bind"),
        InvokeMode::Simulate,
        "Default".to_owned(),
        ".".to_owned(),
        String::new(),
    );
    let app = workspace::workspace_router(config);

    let before = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri("/api/scopes")
                .body(Body::empty())
                .expect("list"),
        )
        .await,
    )
    .await;
    assert_eq!(before["defaultScope"], "default");
    assert_eq!(before["scopes"][0]["id"], "default");

    let target = dir.join("second");
    let create = Request::builder()
        .method("POST")
        .uri("/api/workspace/create")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": target.to_string_lossy(),
                "name": "second",
                "language": "TypeScript",
            })
            .to_string(),
        ))
        .expect("create request");
    let created = body_json(call(app.clone(), create).await).await;
    let new_id = created["scopeId"]
        .as_str()
        .expect("new scope id")
        .to_owned();
    assert!(new_id.starts_with("project-"));

    let after = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri("/api/scopes")
                .body(Body::empty())
                .expect("list after refresh"),
        )
        .await,
    )
    .await;
    assert_eq!(
        after["defaultScope"], "default",
        "the existing single-store default scope must keep its id"
    );
    let scopes = after["scopes"].as_array().expect("scopes");
    let original = scopes
        .iter()
        .find(|scope| scope["label"] == "Default")
        .expect("original scope");
    assert_eq!(original["id"], "default");
    let second = scopes
        .iter()
        .find(|scope| scope["label"] == "second")
        .expect("new scope");
    assert_eq!(second["id"], new_id);

    let _ = std::fs::remove_dir_all(&dir);
}
