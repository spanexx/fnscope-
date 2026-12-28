use super::*;

#[tokio::test]
async fn a_reply_reference_is_persisted_and_quoted_to_the_model() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
        prompts: Arc::clone(&prompts),
    })));
    let post = |body: serde_json::Value| {
        Request::builder()
            .method("POST")
            .uri("/api/assistant")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid assistant request")
    };
    let _ = call(
        app.clone(),
        post(json!({ "fnId": "target", "question": "original question" })),
    )
    .await;
    let response = body_json(
        call(
            app.clone(),
            post(json!({
                "fnId": "target",
                "question": "make it stricter",
                "replyToSeq": 1,
                "replySnippet": "original question"
            })),
        )
        .await,
    )
    .await;
    assert_eq!(response["ok"], true);
    let session = body_json(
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
    let messages = session["messages"].as_array().expect("messages");
    let reply = messages
        .iter()
        .find(|message| message["content"] == "make it stricter")
        .expect("reply turn");
    assert_eq!(reply["replyToSeq"], 1);
    assert_eq!(reply["replySnippet"], "original question");
    let captured = prompts.lock().expect("prompts");
    let prompt = captured.last().expect("prompt");
    assert!(prompt.contains("replying to #m1"));
    assert!(prompt.contains("original question"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn scope_events_project_historical_actions_and_prefer_live_rows() {
    let (app, root, dir) = assistant_store_router(None);
    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session(&root)
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Create it", "complete", None, None)
        .expect("user");
    let actions = r#"[{"verb":"ui","action":"switchView","args":{"view":"map"},"reason":"Show the map"},{"verb":"terminal","action":"run","args":{"command":"echo hi"}}]"#;
    let assistant = store
        .append_assistant_message(
            &session.id,
            "assistant",
            "Done",
            "complete",
            Some(actions),
            Some(&user.id),
        )
        .expect("assistant");
    drop(store);

    let projected = body_json(
        call(
            app.clone(),
            Request::builder()
                .uri(format!(
                    "/api/scopes/default/assistant/scopes/s{}/events",
                    assistant.seq
                ))
                .body(Body::empty())
                .expect("valid request"),
        )
        .await,
    )
    .await;
    assert_eq!(projected["projected"], true);
    assert_eq!(projected["events"][0]["kind"], "ScopeOpened");
    assert_eq!(projected["events"][1]["kind"], "ActionProposed");
    assert_eq!(projected["events"][1]["payload"]["tool"], "ui.switchView");
    assert_eq!(
        projected["events"].as_array().map(Vec::len),
        Some(6),
        "{projected}"
    );

    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("reopen store");
    let scope_id = format!("s{}", assistant.seq);
    store
        .open_agent_scope(
            &scope_id,
            &session.id,
            assistant.seq,
            None,
            "build",
            "Execution Scope",
        )
        .expect("open scope");
    store
        .append_agent_event(
            &session.id,
            &scope_id,
            "ScopeOpened",
            None,
            r#"{"title":"Execution Scope"}"#,
        )
        .expect("event");
    drop(store);

    let live = body_json(
        call(
            app,
            Request::builder()
                .uri(format!(
                    "/api/scopes/default/assistant/scopes/{scope_id}/events"
                ))
                .body(Body::empty())
                .expect("valid request"),
        )
        .await,
    )
    .await;
    assert_eq!(live["projected"], false);
    assert_eq!(live["scope"]["id"], scope_id);
    assert_eq!(live["scope"]["status"], "open");
    assert_eq!(live["events"].as_array().map(Vec::len), Some(1));
    assert_eq!(live["events"][0]["kind"], "ScopeOpened");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn assistant_stream_drops_another_projects_events_that_reuse_the_same_scope_id() {
    let _lock = agent::stream::test_sse_lock();
    let (state, root, dir) = assistant_store_state(None);
    let app = build_router(Arc::clone(&state));
    let store = state.registry.store().expect("store");
    let own = store
        .get_or_create_assistant_session(&root)
        .expect("own session");
    let foreign = store
        .get_or_create_assistant_session("/projects/some-other-project")
        .expect("foreign session");
    let response = call(
        app,
        Request::builder()
            .uri("/api/scopes/default/assistant/stream")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut events = response.into_body().into_data_stream();
    let foreign_event = fnscope_store::AgentEvent {
        id: "ae_foreign".to_owned(),
        scope_id: "s2".to_owned(),
        seq: 1,
        kind: "Observation".to_owned(),
        call_id: None,
        payload_json: r#"{"from":"foreign"}"#.to_owned(),
        created_at: "now".to_owned(),
    };
    let own_event = fnscope_store::AgentEvent {
        id: "ae_own".to_owned(),
        scope_id: "s2".to_owned(),
        seq: 1,
        kind: "ScopeOpened".to_owned(),
        call_id: None,
        payload_json: r#"{"from":"own"}"#.to_owned(),
        created_at: "now".to_owned(),
    };
    agent::stream::publish(&foreign.id, &foreign_event);
    agent::stream::publish(&own.id, &own_event);
    let chunk = next_sse_chunk(&mut events, Duration::from_secs(5)).await;
    assert!(chunk.contains(&own.id), "own frame missing: {chunk}");
    assert!(chunk.contains("ScopeOpened"), "own frame missing: {chunk}");
    assert!(
        chunk.contains("\"sessionId\""),
        "session id missing: {chunk}"
    );
    assert!(
        !chunk.contains(&foreign.id) && !chunk.contains("Observation"),
        "foreign project frame leaked into this stream: {chunk}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn agent_loop_route_runs_read_only_tools_and_streams_persisted_events() {
    let assistant = ListDirAssistant {
        calls: std::sync::atomic::AtomicUsize::new(0),
    };
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(assistant)));
    let response = body_json(
        call(
            app.clone(),
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "target",
                        "question": "What is in this folder?",
                        "agentLoop": true,
                    })
                    .to_string(),
                ))
                .expect("valid request"),
        )
        .await,
    )
    .await;
    assert_eq!(response["ok"], true);
    assert_eq!(response["answer"], "The folder is empty.");
    assert_eq!(response["assistantStatus"], "complete");
    let scope_id = format!("s{}", response["assistantSeq"].as_i64().expect("seq"));
    let events = body_json(
        call(
            app,
            Request::builder()
                .uri(format!(
                    "/api/scopes/default/assistant/scopes/{scope_id}/events"
                ))
                .body(Body::empty())
                .expect("valid request"),
        )
        .await,
    )
    .await;
    assert_eq!(events["projected"], false);
    assert_eq!(events["scope"]["status"], "sealed");
    let kinds: Vec<&str> = events["events"]
        .as_array()
        .expect("events")
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"Observation"));
    assert_eq!(kinds.last(), Some(&"ScopeSealed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn hidden_context_reaches_the_prompt_but_never_the_archive() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
        prompts: Arc::clone(&prompts),
    })));
    let _ = call(
        app.clone(),
        Request::builder()
            .method("POST")
            .uri("/api/assistant")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": "target",
                    "question": "Let's start a new project",
                    "focus": "The user explicitly mentioned: target (src/target.ts:1).",
                    "activeContext": "Active context: {\"activeScope\":\"project-abc\"}",
                })
                .to_string(),
            ))
            .expect("valid assistant request"),
    )
    .await;

    let order = {
        let seen = prompts.lock().expect("prompt log");
        let prompt = seen.last().expect("one prompt").clone();
        let focus_at = prompt.find("explicitly mentioned").expect("focus block");
        let context_at = prompt.find("Active context").expect("context block");
        let question_at = prompt.find("Let's start a new project").expect("question");
        (focus_at, context_at, question_at)
    };
    assert!(
        order.0 < order.1 && order.1 < order.2,
        "prompt order must be focus, context, question"
    );

    let session = body_json(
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
    let messages = session["messages"].as_array().expect("messages");
    let user = messages
        .iter()
        .find(|message| message["role"] == "user")
        .expect("archived user turn");
    assert_eq!(user["content"], "Let's start a new project");
    assert!(
        !messages.iter().any(|message| message["content"]
            .as_str()
            .is_some_and(|content| content.contains("Active context"))),
        "hidden context must never be archived"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn backend_failure_marks_the_placeholder_interrupted() {
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(FailingMockAssistant)));
    let response = call(
        app.clone(),
        assistant_request("/api/assistant", "target", "Will it fail?", Vec::new()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    let failed = body_json(response).await;
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["userSeq"], 1);
    assert_eq!(failed["assistantSeq"], 2);
    assert_eq!(failed["assistantStatus"], "interrupted");

    let session = body_json(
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
    assert_eq!(session["messages"][0]["status"], "complete");
    assert_eq!(session["messages"][1]["status"], "interrupted");
    assert_eq!(session["messages"][1]["content"], "");

    let _ = std::fs::remove_dir_all(&dir);
}
