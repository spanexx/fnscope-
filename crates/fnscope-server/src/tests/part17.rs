use super::*;

#[tokio::test]
async fn watcher_blocked_engine_and_missing_model_fail_closed() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    seed_watcher(
        &state,
        &scope_id,
        &watcher_profile("wat_engine", "missing_engine", "nudge", 5),
    );

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_engine/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = body_json(response).await;
    assert_eq!(run["verdict"], "halt");
    assert!(run["rationale"]
        .as_str()
        .is_some_and(|text| text.contains("not registered")));
    assert!(run["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .any(|finding| finding["key"] == watchers::ENGINE_BLOCKED_KEY));
    assert!(calls.lock().expect("calls").is_empty());

    let (missing_state, _missing_root, missing_dir) = assistant_store_state(None);
    let missing_app = build_router(Arc::clone(&missing_state));
    let missing_scope = missing_state.registry.default_scope();
    seed_watcher(
        &missing_state,
        &missing_scope,
        &watcher_profile("wat_model", "builtin", "nudge", 5),
    );
    let response = call(
        missing_app,
        ai_request(
            "POST",
            &format!("/api/scopes/{missing_scope}/watchers/wat_model/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = body_json(response).await;
    assert_eq!(run["verdict"], "halt");
    assert!(run["rationale"]
        .as_str()
        .is_some_and(|text| text.contains("No Built-in model backend")));
    assert!(run["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .any(|finding| finding["key"] == watchers::MODEL_UNAVAILABLE_KEY));
    let missing_store = missing_state.registry.store().expect("store");
    let row = missing_store
        .get_watcher_scope_state(&missing_scope, "wat_model")
        .expect("state")
        .expect("row");
    assert_eq!(row.last_session_id, None, "no session when no turn ran");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&missing_dir);
}

#[tokio::test]
async fn watcher_profile_update_sets_and_clears_model_overrides() {
    let (assistant, _replies, _calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            "/api/watchers",
            json!({
                "name": "Override watcher",
                "engineId": "builtin",
                "mode": "auto_continue",
                "model": "model-a",
                "thinking": "high",
            }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let created = body_json(response).await;
    let id = created["id"].as_str().expect("watcher id").to_owned();
    assert_eq!(created["model"], "model-a");
    assert_eq!(created["thinking"], "high");

    // Updating one override leaves the other alone.
    let response = call(
        app.clone(),
        ai_request(
            "PUT",
            &format!("/api/watchers/{id}"),
            json!({ "model": "model-b" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, listed) = get_json(app.clone(), "/api/watchers").await;
    let row = listed["watchers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id.as_str())
        .expect("created profile");
    assert_eq!(row["model"], "model-b");
    assert_eq!(row["thinking"], "high");
    assert_eq!(
        row["mode"], "auto_continue",
        "a partial update without mode must keep the saved mode"
    );

    // Present-but-empty values clear the saved overrides back to inherited.
    let response = call(
        app.clone(),
        ai_request(
            "PUT",
            &format!("/api/watchers/{id}"),
            json!({ "model": "", "thinking": "  " }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, listed) = get_json(app.clone(), "/api/watchers").await;
    let row = listed["watchers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id.as_str())
        .expect("created profile");
    assert!(row["model"].is_null());
    assert!(row["thinking"].is_null());
    assert_eq!(row["mode"], "auto_continue");

    // An explicit mode still updates.
    let response = call(
        app.clone(),
        ai_request(
            "PUT",
            &format!("/api/watchers/{id}"),
            json!({ "mode": "audit_only" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(
        app.clone(),
        ai_request(
            "PUT",
            &format!("/api/watchers/{id}"),
            json!({ "mode": "   " }),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a blank mode must not silently reset the watcher"
    );
    let (_, listed) = get_json(app, "/api/watchers").await;
    let row = listed["watchers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id.as_str())
        .expect("created profile");
    assert_eq!(row["mode"], "audit_only");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_malformed_or_failed_turn_halts_and_reset_clears_sessions() {
    let (assistant, _replies, _calls) = ScriptedAssistant::new(vec![
        Ok("Everything looks fine, keep going!".to_owned()),
        Err("provider is down".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    seed_watcher(
        &state,
        &scope_id,
        &watcher_profile("wat_mal", "builtin", "nudge", 5),
    );
    seed_watcher(
        &state,
        &scope_id,
        &watcher_profile("wat_fail", "builtin", "nudge", 5),
    );

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_mal/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let malformed = body_json(response).await;
    assert_eq!(malformed["verdict"], "halt");
    assert!(malformed["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .any(|finding| finding["key"] == watchers::MALFORMED_VERDICT_KEY));
    let malformed_agent = malformed["sessionId"]
        .as_str()
        .expect("malformed run still records its session")
        .to_owned();

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_fail/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let failed = body_json(response).await;
    assert_eq!(failed["verdict"], "halt");
    assert!(failed["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .any(|finding| finding["key"] == watchers::TURN_FAILED_KEY));
    let failed_agent = failed["sessionId"]
        .as_str()
        .expect("failed run records its agent session")
        .to_owned();

    let scope = state.registry.scope(&scope_id).expect("scope");
    let session_key = session_scope_key(&scope);
    assert!(store
        .get_agent_session(&scope_id, &malformed_agent)
        .expect("read")
        .is_some());
    assert!(store
        .get_assistant_session_for_owner(&session_key, "watcher:wat_mal")
        .expect("read")
        .is_some());

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_mal/reset"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ok"], true);
    assert!(store
        .get_agent_session(&scope_id, &malformed_agent)
        .expect("read")
        .is_none());
    assert!(store
        .get_assistant_session_for_owner(&session_key, "watcher:wat_mal")
        .expect("read")
        .is_none());
    assert!(
        store
            .get_agent_session(&scope_id, &failed_agent)
            .expect("read")
            .is_some(),
        "resetting one watcher must not delete another watcher's session"
    );
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_mal")
        .expect("state")
        .expect("row");
    assert_eq!(row.last_session_id, None);
    assert_eq!(row.consecutive_turns, 0);
    let malformed_findings = store
        .list_open_findings(&scope_id, Some("wat_mal"))
        .expect("findings");
    assert!(malformed_findings
        .iter()
        .any(|finding| finding.finding_key == watchers::MALFORMED_VERDICT_KEY));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_wake_denies_mutating_tools_even_when_named_in_the_allowlist() {
    let concrete = Arc::new(ToolAttemptAssistant {
        step: std::sync::atomic::AtomicUsize::new(0),
        advertised: std::sync::Mutex::new(Vec::new()),
    });
    let backend: Arc<dyn assistant::AssistantBackend> = concrete.clone();
    let (state, root, dir) = assistant_store_state(Some(backend));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_ro", "builtin", "nudge", 5);
    profile.allowed_tools_json = json!(["workspace.write_file", "workspace.read_file"]).to_string();
    seed_watcher(&state, &scope_id, &profile);

    let response = call(
        app,
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_ro/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = body_json(response).await;
    assert_eq!(run["ok"], true);
    assert_eq!(
        run["verdict"], "complete",
        "the backend reached its final verdict after the denied tool attempt: {run}"
    );
    assert!(
        !std::path::Path::new(&root)
            .join("watcher-should-not-write.txt")
            .exists(),
        "read-only watcher must never write a file"
    );
    let advertised = concrete.advertised.lock().expect("advertised").clone();
    assert!(
        advertised.len() >= 2,
        "the backend was called before and after the denied tool: {advertised:?}"
    );
    let _ = store;
    let _ = std::fs::remove_dir_all(&dir);
}
