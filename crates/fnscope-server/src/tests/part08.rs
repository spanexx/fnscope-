use super::*;

#[tokio::test]
async fn terminal_create_rejects_a_cwd_that_is_not_a_directory() {
    let app = terminal_app();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-terminal-cwd-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("not-a-directory.txt");
    std::fs::write(&file, b"plain file").expect("temp file");
    let missing = dir.join("missing-directory");

    for cwd in [file, missing] {
        let response = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({
                    "owner": "agent",
                    "command": "printf cwd",
                    "cwd": cwd.to_string_lossy(),
                })),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = body_json(response).await;
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("not a directory"),
            "body: {body}"
        );
    }

    let accepted = call(
        app.clone(),
        terminal_request(
            "POST",
            "/api/terminal/sessions",
            Some(json!({
                "owner": "agent",
                "command": "printf cwd",
                "cwd": dir.to_string_lossy(),
            })),
        ),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let id = body_json(accepted).await["id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let deleted = call(
        app.clone(),
        terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terminal_sse_lag_is_an_explicit_gap() {
    assert_eq!(
        terminal_sse_payload(Err(BroadcastStreamRecvError::Lagged(9))),
        Some(("gap", "{\"missed\":9}".to_owned()))
    );
}

#[tokio::test]
async fn terminal_routes_are_forbidden_on_a_non_loopback_listener() {
    let config = workspace::WorkspaceConfig {
        scopes: Vec::new(),
        default_scope: DEFAULT_SCOPE.to_owned(),
        bind: "0.0.0.0:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(std::env::temp_dir().join(format!(
            "fnscope-terminal-loopback-{}-{}",
            std::process::id(),
            stamp()
        ))),
    };
    let app = build_router(Arc::new(AppState::new(config)));

    let cases = [
        ("GET", "/api/terminal/sessions", None),
        ("GET", "/api/terminal/scope-cwd?scopeId=demo", None),
        (
            "POST",
            "/api/terminal/sessions",
            Some(json!({ "owner": "user" })),
        ),
        (
            "POST",
            "/api/terminal/sessions/term-1/input",
            Some(json!({ "input": "x" })),
        ),
        (
            "POST",
            "/api/terminal/sessions/term-1/resize",
            Some(json!({ "rows": 24, "cols": 80 })),
        ),
        ("GET", "/api/terminal/sessions/term-1/output", None),
        ("GET", "/api/terminal/sessions/term-1/stream", None),
        ("DELETE", "/api/terminal/sessions/term-1", None),
    ];
    for (method, uri, body) in cases {
        let request = match body {
            Some(value) => Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(value.to_string()))
                .expect("valid terminal request"),
            None => Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .expect("valid terminal request"),
        };
        let response = call(app.clone(), request).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn cancel_route_reports_and_cancels_live_turns_for_the_scope() {
    let (state, root, dir) = assistant_store_state(None);
    let id = state.registry.default_scope();
    let token = state.runs.begin(&root, "s1");

    let response =
        session::cancel_scoped_assistant(State(Arc::clone(&state)), AxumPath(id.clone())).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["cancelled"], 1);
    assert!(token.is_cancelled());

    state.runs.end(&root, "s1", &token);
    let response = session::cancel_scoped_assistant(State(Arc::clone(&state)), AxumPath(id)).await;
    let body = body_json(response).await;
    assert_eq!(body["cancelled"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn deleting_a_project_cancels_its_live_turn_before_forgetting() {
    let (state, root, dir) = assistant_store_state(None);
    let id = state.registry.default_scope();
    let token = state.runs.begin(&root, "s1");
    let store = state.registry.store().expect("store");
    let scope_key = fnscope_store::canonical_root(std::path::Path::new(&root)).expect("root key");
    let scope_id = fnscope_store::scope_id_for_root(&scope_key);
    store
        .register_agent_session(&fnscope_store::AgentSession {
            id: "fs_stale".to_owned(),
            project_scope_id: scope_id.clone(),
            session_kind: "subagent".to_owned(),
            parent_session_id: None,
            parent_action_id: None,
            owner_key: Some("subagent:ses_stale".to_owned()),
            engine_id: "opencode".to_owned(),
            external_session_id: Some("ses_stale".to_owned()),
            event_scope_id: "s2.1".to_owned(),
            label: "Run tsc and jest".to_owned(),
            interaction_mode: "read_only".to_owned(),
            model: None,
            thinking: None,
            status: "running".to_owned(),
            created_at: "2026-12-31T23:00:00Z".to_owned(),
            updated_at: "2026-12-31T23:00:00Z".to_owned(),
        })
        .expect("seed stale subagent");

    // Stand in for the loop observing the token and retiring its own entry,
    // so the delete does not sit out the full bounded wait.
    let runs = Arc::clone(&state.runs);
    let watched = token.clone();
    let watched_root = root.clone();
    let watcher = tokio::spawn(async move {
        while !watched.is_cancelled() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        runs.end(&watched_root, "s1", &watched);
    });

    let response = remove_scope(State(Arc::clone(&state)), AxumPath(id)).await;
    assert_eq!(response.status(), StatusCode::OK);
    watcher.await.expect("watcher");
    assert!(token.is_cancelled());
    let store = state.registry.store().expect("store");
    assert!(store
        .blueprint(std::path::Path::new(&root))
        .expect("blueprint")
        .is_none());
    assert!(
        store
            .list_agent_sessions(&scope_id)
            .expect("sessions after delete")
            .is_empty(),
        "removing a project must clear its scope-keyed sessions"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ask_archives_user_and_assistant_turns_with_m_refs() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
        prompts: Arc::clone(&prompts),
    })));

    let response = call(
        app.clone(),
        assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let asked = body_json(response).await;
    assert_eq!(asked["ok"], true);
    assert_eq!(asked["userSeq"], 1);
    assert_eq!(asked["assistantSeq"], 2);
    assert_eq!(asked["assistantStatus"], "complete");
    assert!(asked["sessionId"]
        .as_str()
        .is_some_and(|id| id.starts_with("as_")));

    let session = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri("/api/scopes/default/assistant/session")
                .body(Body::empty())
                .expect("valid session request"),
        )
        .await,
    )
    .await;
    assert_eq!(session["session"]["focusSeq"], 0);
    assert!(session["session"]["cultureNotes"]
        .as_str()
        .is_some_and(|notes| notes.contains("turnMap")));
    assert_eq!(session["messages"][0]["ref"], "m1");
    assert_eq!(session["messages"][0]["role"], "user");
    assert_eq!(session["messages"][0]["content"], "What does it do?");
    assert_eq!(session["messages"][0]["status"], "complete");
    assert_eq!(session["messages"][1]["ref"], "m2");
    assert_eq!(session["messages"][1]["role"], "assistant");
    assert_eq!(
        session["messages"][1]["content"],
        "The selected function reads its input and returns a value."
    );
    assert_eq!(session["messages"][1]["status"], "complete");

    let global = body_json(
        call(
            app,
            Request::builder()
                .uri(format!(
                    "/api/assistant/session?scopeId={}",
                    encode_query(&root)
                ))
                .body(Body::empty())
                .expect("valid global session request"),
        )
        .await,
    )
    .await;
    assert_eq!(global["messages"].as_array().map(Vec::len), Some(2));
    assert_eq!(global["session"]["scopeId"], root);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn session_reset_advances_focus_and_keeps_the_archive() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, root, dir) = assistant_store_router(Some(Arc::new(MockAssistant { prompts })));
    let _ = call(
        app.clone(),
        assistant_request("/api/assistant", "target", "First?", Vec::new()),
    )
    .await;
    let _ = call(
        app.clone(),
        assistant_request("/api/assistant", "target", "Second?", Vec::new()),
    )
    .await;

    let reset = body_json(
        call(
            app.clone(),
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/assistant/session/reset?scopeId={}",
                    encode_query(&root)
                ))
                .body(Body::empty())
                .expect("valid reset request"),
        )
        .await,
    )
    .await;
    assert_eq!(reset["session"]["focusSeq"], 4);
    assert_eq!(reset["session"]["cultureNotes"], "");
    assert_eq!(reset["messages"].as_array().map(Vec::len), Some(4));

    let missing = call(
        app.clone(),
        Request::builder()
            .uri("/api/assistant/session")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let unknown = call(
        app,
        Request::builder()
            .uri("/api/assistant/session?scopeId=not-a-scope")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn browser_history_is_seeded_once_on_the_first_archived_ask() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant { prompts })));
    let with_history = |question: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/assistant")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": "target",
                    "question": question,
                    "history": [
                        { "role": "user", "content": "earlier question" },
                        { "role": "assistant", "content": "earlier answer" }
                    ],
                })
                .to_string(),
            ))
            .expect("valid assistant request")
    };

    let _ = call(app.clone(), with_history("first new?")).await;
    let first = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri("/api/scopes/default/assistant/session")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await,
    )
    .await;
    let messages = first["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0]["content"], "earlier question");
    assert_eq!(messages[1]["content"], "earlier answer");
    assert_eq!(messages[2]["ref"], "m3");
    assert_eq!(messages[2]["content"], "first new?");

    let _ = call(app.clone(), with_history("second new?")).await;
    let second = body_json(
        call(
            app,
            Request::builder()
                .uri("/api/scopes/default/assistant/session")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await,
    )
    .await;
    let messages = second["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 6, "history must not be seeded twice");
    assert_eq!(
        messages
            .iter()
            .filter(|message| message["content"] == "earlier answer")
            .count(),
        1
    );

    let _ = std::fs::remove_dir_all(&dir);
}
