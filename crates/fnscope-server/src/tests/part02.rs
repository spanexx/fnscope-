use super::*;

#[tokio::test]
async fn python_missing_dependency_falls_back_with_the_package_name() {
    if !python_is_available() {
        return;
    }
    let (dir, manifest) = write_python_manifest("f", "missing_dep.py", &[]);
    let app = router(config(manifest, InvokeMode::Python));
    let response = call(app, invoke_request("f-fn", json!({}))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["ok"], true, "the simulated trace must survive: {text}");
    let error = body["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("Live Python unavailable")
            && error.contains("module 'missing_dep' imports 'fnscope_missing_dependency_xyz'"),
        "unexpected fallback: {text}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn output_cap_kills_a_noisy_process() {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg("while true; do printf x; done")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let limits = runner::RunLimits {
        timeout: Duration::from_secs(5),
        max_output_bytes: 1024,
        ..runner::RunLimits::default()
    };
    let error = runner::execute_bounded(command, &limits)
        .expect_err("an unbounded writer must hit the output cap");
    assert!(
        error.contains("wrote more than 1024 bytes"),
        "unexpected cap error: {error}"
    );
    assert!(error.contains("Partial output saved to"), "{error}");
    if let Some(path) = error
        .split("Partial output saved to ")
        .nth(1)
        .and_then(|rest| rest.split(" (use workspace").next())
    {
        let _ = std::fs::remove_file(path);
        if let Some(parent) = std::path::Path::new(path).parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

#[tokio::test]
async fn session_routes_list_the_tree_and_reject_read_only_prompts() {
    let (state, _root, dir) = assistant_store_state(None);
    let store = state.registry.store().expect("store");
    let project_scope = state.registry.scopes().first().expect("scope").id.clone();
    let child = store
        .register_agent_session(&fnscope_store::AgentSession {
            id: String::new(),
            project_scope_id: project_scope.clone(),
            session_kind: "subagent".to_owned(),
            parent_session_id: Some("parent".to_owned()),
            parent_action_id: Some("call-1".to_owned()),
            owner_key: Some("subagent:ses_child".to_owned()),
            engine_id: "opencode".to_owned(),
            external_session_id: Some("ses_child".to_owned()),
            event_scope_id: "s1.1".to_owned(),
            label: "Ledger drafts".to_owned(),
            interaction_mode: "read_only".to_owned(),
            model: None,
            thinking: None,
            status: "running".to_owned(),
            created_at: "2026-12-19T00:00:00Z".to_owned(),
            updated_at: "2026-12-19T00:00:00Z".to_owned(),
        })
        .expect("child session");
    let app = build_router(state);

    let listed = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri(format!("/api/scopes/{project_scope}/sessions"))
                .body(Body::empty())
                .expect("request"),
        )
        .await,
    )
    .await;
    let rows = listed["sessions"].as_array().expect("sessions");
    assert!(
        rows.iter()
            .any(|row| row["id"] == child.id.as_str() && row["interactionMode"] == "read_only"),
        "child row missing: {listed}"
    );

    let refused = call(
        app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/scopes/{project_scope}/assistant"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": "",
                    "question": "steer the child",
                    "targetSessionId": child.id,
                })
                .to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn assistant_answers_with_selected_source_and_callers_only() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let response = call(
        app,
        assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], true);
    assert_eq!(
        body["answer"],
        "The selected function reads its input and returns a value."
    );
    assert_eq!(body["context"]["sourceIncluded"], true);
    assert_eq!(body["context"]["callers"], 1);
    assert_eq!(body["context"]["callees"], 0);
    assert_eq!(body["context"]["included"], 0);

    let prompt = prompts.lock().expect("prompt log").join("\n");
    assert!(prompt.contains("export function target"));
    assert!(prompt.contains("Callers (colors):"));
    assert!(prompt.contains("caller"));
    assert!(prompt.contains("Question: What does it do?"));
    assert!(!prompt.contains("export function caller"));
    assert!(!prompt.contains("unrelated"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn assistant_allows_a_scope_level_turn_without_legacy_actions() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(ActionMockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let response = call(
        app,
        assistant_request("/api/assistant", "", "Create a User schema", Vec::new()),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], true);
    assert_eq!(body["answer"], "Creating the schema.");
    assert_eq!(body["context"]["scopeOnly"], true);
    assert_eq!(body["context"]["fnId"], "");
    assert_eq!(body["context"]["name"], "Default");
    assert!(body.get("actions").is_none());

    let prompt = prompts.lock().expect("prompt log").join("\n");
    assert!(prompt.contains("No function is selected"));
    assert!(prompt.contains("Question: Create a User schema"));
    assert!(!prompt.contains("fnscope-actions"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn a_text_only_model_rejects_an_image_before_the_backend_runs() {
    let path = write_assistant_manifest();
    let ai_path = write_ai_model(&unique_ai_path(), "text-only-model");
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router_with_ai(
        path.clone(),
        Some(Arc::new(ImageMockAssistant {
            seen: Arc::clone(&seen),
        })),
        ai_path.clone(),
    );
    let response = call(
        app,
        assistant_request_with_image("/api/assistant", "target", "data:image/jpeg;base64,AAAA"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert!(body["error"]
        .as_str()
        .is_some_and(|error| error.contains("does not accept images")));
    assert!(seen.lock().expect("image log").is_empty());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&ai_path);
}

#[tokio::test]
async fn a_vision_model_receives_the_validated_image_once() {
    let path = write_assistant_manifest();
    let ai_path = write_ai_model(&unique_ai_path(), "gpt-4o-mini");
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router_with_ai(
        path.clone(),
        Some(Arc::new(ImageMockAssistant {
            seen: Arc::clone(&seen),
        })),
        ai_path.clone(),
    );
    let image = "data:image/jpeg;base64,BBBB";
    let response = call(
        app,
        assistant_request_with_image("/api/assistant", "target", image),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], true);
    let logged = seen.lock().expect("image log");
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].as_deref(), Some(image));
    drop(logged);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&ai_path);
}

#[tokio::test]
async fn assistant_can_include_a_direct_neighbour_source() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let response = call(
        app,
        assistant_request(
            "/api/scopes/default/assistant",
            "target",
            "Show me the caller",
            vec!["caller"],
        ),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["context"]["included"], 1);
    let prompt = prompts.lock().expect("prompt log").join("\n");
    assert!(prompt.contains("Requested neighbour records"));
    assert!(prompt.contains("export function caller"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn assistant_rejects_a_malformed_screen_snapshot() {
    let path = write_assistant_manifest();
    let app = assistant_router(
        path,
        Some(Arc::new(MockAssistant {
            prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
        })),
    );
    let response = call(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/assistant")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": "target",
                    "question": "What changed?",
                    "include": [],
                    "screenSnapshot": {
                        "view": "node",
                        "theme": "neon",
                        "inspectorOpen": false,
                        "hasBlueprint": false,
                        "scope": { "level": "project" },
                        "selection": {
                            "nodeIds": [],
                            "edgeIds": [],
                            "draftSelectedIds": [],
                            "schemaSelectedIds": []
                        },
                        "draftSelectedIds": [],
                        "schemaSelectedIds": [],
                        "panels": {
                            "assistant": { "open": false, "mode": "docked" },
                            "terminal": { "open": false, "mode": "docked" },
                            "inspector": { "open": false, "mode": "docked" },
                            "diff": { "open": false, "mode": "docked" },
                            "breadcrumbs": { "open": false, "mode": "docked" }
                        },
                        "terminal": { "open": false, "tab": "pty", "sessionId": null },
                        "invokeMode": "live"
                    }
                })
                .to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn assistant_without_a_backend_reports_a_setup_state() {
    let path = write_assistant_manifest();
    let app = assistant_router(path.clone(), None);
    let response = call(
        app,
        assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], false);
    assert!(body["error"]
        .as_str()
        .expect("error text")
        .contains("not configured"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn assistant_rejects_unknown_functions_and_empty_questions() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let unknown = call(
        app.clone(),
        assistant_request("/api/assistant", "missing", "What is this?", Vec::new()),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    let empty = call(
        app,
        assistant_request("/api/assistant", "target", "   ", Vec::new()),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
    assert!(prompts.lock().expect("prompt log").is_empty());
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn health_reports_whether_the_assistant_is_configured() {
    let path = write_assistant_manifest();
    let without = assistant_router(path.clone(), None);
    let body: Value = serde_json::from_str(
        &body_text(
            call(
                without,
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
    assert_eq!(body["assistant"]["configured"], false);

    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let with = assistant_router(path.clone(), Some(Arc::new(MockAssistant { prompts })));
    let body: Value = serde_json::from_str(
        &body_text(
            call(
                with,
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
    assert_eq!(body["assistant"]["configured"], true);
    let _ = std::fs::remove_file(&path);
}
