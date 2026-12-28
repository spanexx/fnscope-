use super::*;

#[tokio::test]
async fn second_ask_history_comes_from_the_archive_not_request_history() {
    let histories = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (app, _root, dir) =
        assistant_store_router(Some(std::sync::Arc::new(HistoryMockAssistant {
            histories: std::sync::Arc::clone(&histories),
            calls,
        })));

    let first = call(
        app.clone(),
        assistant_request(
            "/api/assistant",
            "target",
            "First archived question",
            Vec::new(),
        ),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);

    let second = call(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/assistant")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": "target",
                    "question": "Second archived question",
                    "history": [
                        { "role": "user", "content": "browser-only sentinel question" },
                        { "role": "assistant", "content": "browser-only sentinel answer" }
                    ],
                })
                .to_string(),
            ))
            .expect("valid assistant request"),
    )
    .await;
    assert_eq!(second.status(), StatusCode::OK);

    let recorded = histories.lock().expect("history log");
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded[0].is_empty(),
        "first ask has no archived prior turns"
    );
    let history = &recorded[1];
    assert!(history
        .iter()
        .any(|message| message.content == "First archived question"));
    assert!(history
        .iter()
        .any(|message| message.content == "archive answer 0"));
    assert!(
        !history
            .iter()
            .any(|message| message.content.contains("browser-only")),
        "request.history must not reach the model once the archive exists"
    );
    assert!(
        !history
            .iter()
            .any(|message| message.content.contains("Second archived question")),
        "the current question belongs to the tail, not the hot window"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn global_ai_settings_save_does_not_mutate_existing_sessions() {
    let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, _root, dir) =
        assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

    // Reading the session creates it with the current effective defaults.
    let before = body_json(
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
    assert_eq!(before["session"]["tokenCeiling"], 200_000);
    assert_eq!(before["session"]["compactionMode"], "deterministic");

    let saved = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "http://127.0.0.1:9/v1",
                "model": "mock",
                "tokenCeiling": 200000,
                "compactionMode": "llm",
            }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let view = body_json(saved).await;
    assert_eq!(view["tokenCeiling"], 200_000);
    assert_eq!(view["compactionMode"], "llm");

    let after = body_json(
        call(
            app,
            Request::builder()
                .uri("/api/scopes/default/assistant/session")
                .body(Body::empty())
                .expect("valid session request"),
        )
        .await,
    )
    .await;
    assert_eq!(after["session"]["tokenCeiling"], 200_000);
    assert_eq!(after["session"]["compactionMode"], "deterministic");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_new_session_inherits_the_effective_ai_settings() {
    let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, _root, dir) =
        assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

    let saved = call(
        app.clone(),
        ai_request(
            "PUT",
            "/api/ai/settings",
            json!({
                "baseUrl": "http://127.0.0.1:9/v1",
                "model": "mock",
                "tokenCeiling": 200000,
                "compactionMode": "llm",
            }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);

    let session = body_json(
        call(
            app,
            Request::builder()
                .uri("/api/scopes/default/assistant/session")
                .body(Body::empty())
                .expect("valid session request"),
        )
        .await,
    )
    .await;
    assert_eq!(session["session"]["tokenCeiling"], 200_000);
    assert_eq!(session["session"]["compactionMode"], "llm");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn scoped_session_settings_update_only_that_scope_and_validate() {
    let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (app, root, dir) =
        assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

    // Seed a second project directly so the route has something it must not touch.
    let other_store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
    other_store
        .get_or_create_assistant_session_with_defaults("/projects/other", 16_000, "deterministic")
        .expect("other session");
    drop(other_store);

    let updated = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/scopes/default/assistant/session/settings",
            json!({ "tokenCeiling": 200000, "compactionMode": "llm" }),
        ),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let body = body_json(updated).await;
    assert_eq!(body["session"]["tokenCeiling"], 200_000);
    assert_eq!(body["session"]["compactionMode"], "llm");
    assert!(body["messages"].is_array());

    let current = body_json(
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
    assert_eq!(current["session"]["tokenCeiling"], 200_000);

    let other_store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
    let other = other_store
        .get_or_create_assistant_session_with_defaults("/projects/other", 200_000, "llm")
        .expect("other session");
    assert_eq!(other.token_ceiling, 16_000);
    assert_eq!(other.compaction_mode, "deterministic");
    drop(other_store);

    let bad_ceiling = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/scopes/default/assistant/session/settings",
            json!({ "tokenCeiling": 12000, "compactionMode": "llm" }),
        ),
    )
    .await;
    assert_eq!(bad_ceiling.status(), StatusCode::BAD_REQUEST);
    let bad_mode = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/scopes/default/assistant/session/settings",
            json!({ "tokenCeiling": 50000, "compactionMode": "magic" }),
        ),
    )
    .await;
    assert_eq!(bad_mode.status(), StatusCode::BAD_REQUEST);
    let blank = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/assistant/session/settings",
            json!({ "tokenCeiling": 50000, "compactionMode": "deterministic" }),
        ),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::BAD_REQUEST);

    let global = call(
        app,
        ai_request(
            "POST",
            &format!(
                "/api/assistant/session/settings?scopeId={}",
                encode_query(&root)
            ),
            json!({ "tokenCeiling": 16000, "compactionMode": "deterministic" }),
        ),
    )
    .await;
    assert_eq!(global.status(), StatusCode::OK);
    let body = body_json(global).await;
    assert_eq!(body["session"]["tokenCeiling"], 16_000);
    assert_eq!(body["session"]["compactionMode"], "deterministic");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn plain_assistant_turns_archive_complete_without_actions_json() {
    let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
        prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
    })));
    let response = call(
        app.clone(),
        assistant_request("/api/assistant", "target", "Explain it", Vec::new()),
    )
    .await;
    let answered = body_json(response).await;
    assert_eq!(answered["assistantStatus"], "complete");
    assert!(answered.get("actions").is_none());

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
    assert_eq!(session["messages"][1]["status"], "complete");
    assert!(session["messages"][1].get("actions").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
