use super::*;

#[tokio::test]
async fn create_workspace_registers_an_empty_scope_and_returns_its_blueprint() {
    let dir =
        std::env::temp_dir().join(format!("fnscope-create-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

    let app = workspace::workspace_router(store_workspace_config(&dir));
    let target = dir.join("demo");
    let request = Request::builder()
        .method("POST")
        .uri("/api/workspace/create")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": target.to_string_lossy(),
                "name": "demo",
                "language": "TypeScript",
                "framework": "NestJS",
                "database": "PostgreSQL + Prisma",
                "notes": "orders API",
            })
            .to_string(),
        ))
        .expect("valid create request");

    let response = call(app.clone(), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    let scope_id = body["scopeId"]
        .as_str()
        .expect("a scope id is returned")
        .to_owned();
    assert!(scope_id.starts_with("project-"));
    assert_eq!(body["project"]["language"], "TypeScript");
    assert!(target.is_dir(), "the project directory must be created");

    let list = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri("/api/scopes")
                .body(Body::empty())
                .expect("valid list request"),
        )
        .await,
    )
    .await;
    let scopes = list["scopes"].as_array().expect("scope array");
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0]["id"].as_str(), Some(scope_id.as_str()));
    assert_eq!(scopes[0]["functionCount"], 0);
    assert_eq!(scopes[0]["available"], true);
    assert_eq!(scopes[0]["blueprint"]["name"], "demo");
    assert_eq!(scopes[0]["blueprint"]["language"], "TypeScript");

    let blueprint = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri(format!("/api/scopes/{scope_id}/blueprint"))
                .body(Body::empty())
                .expect("valid blueprint request"),
        )
        .await,
    )
    .await;
    assert_eq!(blueprint["language"], "TypeScript");
    assert_eq!(blueprint["framework"], "NestJS");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn create_workspace_derives_folder_name_and_makes_stack_optional() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-create-folder-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

    let app = workspace::workspace_router(store_workspace_config(&dir));
    let target = dir.join("notes-only");
    let request = Request::builder()
        .method("POST")
        .uri("/api/workspace/create")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "path": target.to_string_lossy() }).to_string(),
        ))
        .expect("valid create request");

    let response = call(app.clone(), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["project"]["name"], "notes-only");
    assert_eq!(body["project"]["language"], "");
    assert_eq!(body["folder"]["name"], "notes-only");
    assert_eq!(body["folder"]["rootDir"], "notes-only");
    assert!(body["project"].get("framework").is_none());
    assert!(target.is_dir(), "the project directory must be created");

    let scope_id = body["scopeId"].as_str().expect("scopeId").to_owned();
    let listed = body_json(
        call(
            app,
            Request::builder()
                .uri(format!("/api/scopes/{scope_id}/files"))
                .body(Body::empty())
                .expect("valid files request"),
        )
        .await,
    )
    .await;
    assert_eq!(listed["ok"], true);
    assert_eq!(listed["files"].as_array().map(Vec::len), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn create_workspace_rejects_an_unsafe_name() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-create-bad-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

    let app = workspace::workspace_router(store_workspace_config(&dir));
    for name in ["../escape", "a/b", ".."] {
        let request = Request::builder()
            .method("POST")
            .uri("/api/workspace/create")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "path": dir.join("unsafe").to_string_lossy(),
                    "name": name,
                    "language": "Rust",
                })
                .to_string(),
            ))
            .expect("valid create request");
        let response = call(app.clone(), request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "name {name:?}");
    }

    assert!(!dir.join("unsafe").exists(), "no directory may be created");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_blueprint_route_resolves_a_path() {
    let dir =
        std::env::temp_dir().join(format!("fnscope-ws-bp-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

    let app = workspace::workspace_router(store_workspace_config(&dir));
    let target = dir.join("demo");
    let create = Request::builder()
        .method("POST")
        .uri("/api/workspace/create")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": target.to_string_lossy(),
                "name": "demo",
                "language": "Go",
            })
            .to_string(),
        ))
        .expect("valid create request");
    let created = body_json(call(app.clone(), create).await).await;
    let scope_id = created["scopeId"].as_str().expect("scopeId").to_owned();

    let response = call(
        app.clone(),
        Request::builder()
            .uri(blueprint_uri(&target))
            .body(Body::empty())
            .expect("valid blueprint request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["scopeId"].as_str(), Some(scope_id.as_str()));
    assert_eq!(body["project"]["language"], "Go");

    let missing = call(
        app,
        Request::builder()
            .uri(blueprint_uri(&dir.join("absent")))
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn blueprint_check_route_is_read_only_and_maps_scope_statuses() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-blueprint-check-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/schemas"),
            Some(json!({
                "name": "Wallet",
                "fields": [
                    {"name": "id", "fieldType": "uuid", "required": true},
                    {"name": "balance", "fieldType": "float", "required": true}
                ]
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);

    let checked = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/blueprint/check"),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(checked.status(), StatusCode::OK);
    let body = body_json(checked).await;
    let findings = body["findings"].as_array().expect("findings array");
    assert!(findings
        .iter()
        .any(|finding| finding["rule"] == "money_as_float"));
    assert_eq!(body["checked"]["schemas"], 1);
    assert_eq!(body["checked"]["drafts"], 0);
    assert_eq!(body["checked"]["edges"], 0);
    assert_eq!(body["checked"]["rules"], 9);

    // The check must not touch the stored schema.
    let listed = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("/api/scopes/{scope_id}/schemas"), None),
        )
        .await,
    )
    .await;
    assert_eq!(listed["schemas"][0]["fields"][1]["fieldType"], "float");

    let missing = call(
        app,
        schema_request("POST", "/api/scopes/absent/blueprint/check", None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // A database path that is a directory makes the store fail to open; the route
    // must answer 503 instead of panicking or falling back to an empty check.
    let mut config = store_workspace_config(&dir);
    config.db_path = Some(dir.clone());
    config.scopes = vec![workspace::ScopeConfig {
        id: "demo".to_owned(),
        label: "demo".to_owned(),
        note: String::new(),
        scan_root: dir.clone(),
        display_root: ".".to_owned(),
        manifest_path: PathBuf::new(),
        project_root: Some(dir.to_string_lossy().into_owned()),
        default_function_id: None,
        invoke_mode: Some(InvokeMode::Simulate),
    }];
    config.default_scope = "demo".to_owned();
    let unavailable = call(
        workspace::workspace_router(config),
        schema_request("POST", "/api/scopes/demo/blueprint/check", None),
    )
    .await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

    let _ = std::fs::remove_dir_all(&dir);
}
