use super::*;

#[tokio::test]
async fn ai_settings_save_masks_the_key_and_applies_immediately() {
    let manifest = write_assistant_manifest();
    let path = unique_ai_path();
    let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

    let response = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "http://127.0.0.1:4320/v1",
                "model": "mock-model",
                "apiKey": "sk-test-1234",
                "enrichScans": true,
            }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    assert!(!text.contains("sk-test-1234"), "key leaked: {text}");
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["configured"], true);
    assert_eq!(body["source"], "saved");
    assert_eq!(body["apiKeySet"], true);
    assert_eq!(body["apiKeyHint"], "…1234");
    assert_eq!(body["enrichScans"], true);
    assert!(path.exists());

    let health: Value = serde_json::from_str(
        &body_text(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await,
    )
    .expect("valid JSON");
    assert_eq!(health["assistant"]["configured"], true);

    let view: Value = serde_json::from_str(
        &body_text(
            call(
                app,
                Request::builder()
                    .uri("/api/ai/settings")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await,
    )
    .expect("valid JSON");
    assert_eq!(view["model"], "mock-model");
    assert!(!view.to_string().contains("sk-test-1234"));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&manifest);
}

#[tokio::test]
async fn ai_settings_reset_returns_to_unsaved_state() {
    let manifest = write_assistant_manifest();
    let path = unique_ai_path();
    let app = assistant_router_with_ai(manifest.clone(), None, path.clone());
    let saved = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "https://api.example.com/v1",
                "model": "m",
                "apiKey": "sk-secret",
            }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert!(path.exists());

    let removed = call(app, ai_request("DELETE", "/api/ai/settings", json!({}))).await;
    assert_eq!(removed.status(), StatusCode::OK);
    assert!(!path.exists());
    let body: Value = serde_json::from_str(&body_text(removed).await).expect("valid JSON");
    assert_ne!(body["source"], "saved");
    let _ = std::fs::remove_file(&manifest);
}

#[tokio::test]
async fn ai_settings_rejects_bad_url_and_reports_unconfigured_test() {
    let manifest = write_assistant_manifest();
    let path = unique_ai_path();
    let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

    let bad = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({ "baseUrl": "file:///etc/passwd", "model": "m" }),
        ),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert!(!path.exists(), "invalid settings must not be written");

    let remote = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({ "baseUrl": "https://api.example.com/v1", "model": "m" }),
        ),
    )
    .await;
    let body: Value = serde_json::from_str(&body_text(remote).await).expect("valid JSON");
    assert_eq!(body["configured"], false);

    let tested = call(app, ai_request("POST", "/api/ai/test", json!({}))).await;
    assert_eq!(tested.status(), StatusCode::SERVICE_UNAVAILABLE);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&manifest);
}

#[tokio::test]
async fn ai_settings_blank_key_keeps_existing_and_clear_removes_it() {
    let manifest = write_assistant_manifest();
    let path = unique_ai_path();
    let app = assistant_router_with_ai(manifest.clone(), None, path.clone());
    let first = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "https://api.example.com/v1",
                "model": "m",
                "apiKey": "sk-keep-5678",
            }),
        ),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);

    let kept = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "https://api.example.com/v1",
                "model": "m2",
                "apiKey": "",
            }),
        ),
    )
    .await;
    let body: Value = serde_json::from_str(&body_text(kept).await).expect("valid JSON");
    assert_eq!(body["apiKeySet"], true);
    assert_eq!(body["apiKeyHint"], "…5678");

    let cleared = call(
        app,
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "https://api.example.com/v1",
                "model": "m2",
                "clearApiKey": true,
            }),
        ),
    )
    .await;
    let body: Value = serde_json::from_str(&body_text(cleared).await).expect("valid JSON");
    assert_eq!(body["apiKeySet"], false);
    assert_eq!(body["configured"], false);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&manifest);
}

#[tokio::test]
async fn ai_profiles_crud_activate_and_mask_keys() {
    let manifest = write_assistant_manifest();
    let path = unique_ai_path();
    let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

    let created = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/ai/profiles",
            json!({
                "name": "Local Ollama",
                "baseUrl": "http://127.0.0.1:11434/v1",
                "apiKey": "sk-profile-9876",
                "model": "qwen2.5-coder",
                "models": ["qwen2.5-coder", "llama3.2"],
                "activate": true,
            }),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_text = body_text(created).await;
    assert!(!created_text.contains("sk-profile-9876"));
    let created_body: Value = serde_json::from_str(&created_text).expect("valid JSON");
    let id = created_body["profile"]["id"]
        .as_str()
        .expect("profile id")
        .to_owned();
    assert_eq!(created_body["profile"]["active"], true);
    assert_eq!(created_body["profile"]["apiKeyHint"], "…9876");
    assert_eq!(created_body["settings"]["activeProfileId"], id);
    assert_eq!(created_body["settings"]["model"], "qwen2.5-coder");

    let listed = call(
        app.clone(),
        ai_request("GET", "/api/ai/profiles", json!({})),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed_body: Value = serde_json::from_str(&body_text(listed).await).expect("valid JSON");
    assert_eq!(listed_body["activeProfileId"], id);
    assert_eq!(
        listed_body["profiles"].as_array().expect("profiles").len(),
        1
    );

    let activated = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/ai/profiles/{id}/activate"),
            json!({ "model": "llama3.2" }),
        ),
    )
    .await;
    assert_eq!(activated.status(), StatusCode::OK);
    let activated_body: Value =
        serde_json::from_str(&body_text(activated).await).expect("valid JSON");
    assert_eq!(activated_body["model"], "llama3.2");

    let bad_delete = call(
        app.clone(),
        ai_request("DELETE", "/api/ai/profiles/missing", json!({})),
    )
    .await;
    assert_eq!(bad_delete.status(), StatusCode::NOT_FOUND);

    let deleted = call(
        app,
        ai_request("DELETE", &format!("/api/ai/profiles/{id}"), json!({})),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let deleted_body: Value = serde_json::from_str(&body_text(deleted).await).expect("valid JSON");
    assert_eq!(deleted_body["activeProfileId"], "");
    assert_eq!(
        deleted_body["profiles"].as_array().expect("profiles").len(),
        0
    );

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&manifest);
}

#[tokio::test]
async fn node_invocation_passes_a_scalar_parameter_by_name() {
    if !node_is_available() {
        return;
    }

    let dir = std::env::current_dir()
        .expect("cwd")
        .join("target")
        .join(format!(
            "fnscope-node-scalar-{}-{}",
            std::process::id(),
            stamp()
        ));
    std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
    std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
    let module_path = dir.join("shout.mjs");
    std::fs::write(
        &module_path,
        "export function shout(text) { return String(text).toUpperCase() }\n",
    )
    .expect("module must be writable");

    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-11-25T12:00:00Z".to_owned(),
        root_dir: dir.to_string_lossy().into_owned(),
        functions: vec![FnRecord {
            id: "shout-fn".to_owned(),
            name: "shout".to_owned(),
            module: "shout.mjs".to_owned(),
            file_path: "shout.mjs".to_owned(),
            ast_hash: format!("sha256:{}", "c".repeat(64)),
            parameters: vec![Parameter {
                input_id: String::new(),
                name: "text".to_owned(),
                type_: "string".to_owned(),
                required: true,
                default_value: None,
                description: String::new(),
            }],
            ..Default::default()
        }],
    };
    let manifest_path = dir.join("fn-graph.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_vec(&graph).expect("graph serializes"),
    )
    .expect("manifest must be writable");

    let app = router(config(manifest_path.clone(), InvokeMode::Node));
    let response = call(app, invoke_request("shout-fn", json!({ "text": "hi" }))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["ok"], true, "response: {text}");
    assert_eq!(body["data"].as_str(), Some("HI"), "response: {text}");

    let _ = std::fs::remove_file(&manifest_path);
    let _ = std::fs::remove_file(&module_path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn open_workspace_scans_a_folder_and_registers_it() {
    let dir = std::env::temp_dir().join(format!("fnscope-open-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("temp project must be creatable");
    std::fs::write(
        dir.join("hello.ts"),
        "export function hello(name: string) { return name; }\n",
    )
    .expect("source file must be writable");

    let config = workspace::WorkspaceConfig {
        scopes: Vec::new(),
        default_scope: DEFAULT_SCOPE.to_owned(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(dir.join("fnscope.db")),
    };
    let app = workspace::workspace_router(config);
    let request = Request::builder()
        .method("POST")
        .uri("/api/workspace/open")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "path": dir.to_string_lossy() }).to_string(),
        ))
        .expect("valid open request");

    let response = call(app.clone(), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true, "body: {body}");
    let scope_id = body["scopeId"]
        .as_str()
        .expect("a scope id is returned")
        .to_owned();
    assert!(scope_id.starts_with("project-"));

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
    assert_eq!(list["scopes"][0]["id"].as_str(), Some(scope_id.as_str()));
    assert_eq!(list["scopes"][0]["available"], true);
    assert_eq!(list["scopes"][0]["functionCount"], 1);

    let graph = body_json(
        call(
            app,
            Request::builder()
                .uri(format!("/api/scopes/{scope_id}/fn-graph.json"))
                .body(Body::empty())
                .expect("valid graph request"),
        )
        .await,
    )
    .await;
    assert_eq!(graph["functions"][0]["name"], "hello");

    let _ = std::fs::remove_dir_all(&dir);
}
