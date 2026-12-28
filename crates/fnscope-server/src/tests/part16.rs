use super::*;

#[tokio::test]
async fn watcher_auto_continues_queue_fifo_while_main_conversation_is_busy() {
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let assistant = QueueFifoAssistant {
        calls: Arc::clone(&calls),
    };
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");
    for id in ["wat_a", "wat_b"] {
        let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
        profile.countdown_seconds = 300;
        seed_watcher(&state, &scope_id, &profile);
    }

    let busy = state
        .turns
        .start_human(&project_key, "main", None)
        .await
        .expect("hold main conversation");
    let first = tokio::spawn({
        let state = Arc::clone(&state);
        let scope_id = scope_id.clone();
        async move {
            dispatch_watcher_auto_continue(&state, &scope_id, "wat_a", "Keep A going").await;
        }
    });
    let second = tokio::spawn({
        let state = Arc::clone(&state);
        let scope_id = scope_id.clone();
        async move {
            dispatch_watcher_auto_continue(&state, &scope_id, "wat_b", "Keep B going").await;
        }
    });
    wait_for_queued_turns(&state, &project_key, "main", 2).await;
    let status = state.turns.status(&project_key, "main");
    assert_eq!(
        status.active_turn.as_ref().map(|turn| turn.id.as_str()),
        Some(busy.id())
    );
    assert_eq!(status.queued.len(), 2);
    assert!(
        !first.is_finished(),
        "first watcher waits for main to be idle"
    );
    assert!(
        !second.is_finished(),
        "second watcher waits behind the first"
    );

    busy.finish("completed", None);
    drop(busy);
    tokio::time::timeout(Duration::from_secs(10), async {
        let _ = first.await.expect("first dispatch join");
        let _ = second.await.expect("second dispatch join");
    })
    .await
    .expect("queued watcher auto-continues should finish");

    let main_id = store
        .get_assistant_session(&project_key)
        .expect("session")
        .expect("main session")
        .id;
    let messages = store
        .list_assistant_messages(&main_id, 20)
        .expect("messages");
    assert_eq!(messages.len(), 4, "both queued watchers archived turns");
    assert_eq!(messages[0].content, "Keep A going");
    assert_eq!(messages[0].origin.as_deref(), Some("watcher:wat_a"));
    assert_eq!(messages[1].content, "A continued.");
    assert_eq!(messages[1].origin.as_deref(), Some("watcher:wat_a"));
    assert_eq!(messages[2].content, "Keep B going");
    assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_b"));
    assert_eq!(messages[3].content, "B continued.");
    assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_b"));
    assert!(
        messages[0].seq < messages[2].seq,
        "queued watchers run in FIFO order"
    );
    for _ in 0..250 {
        let watcher_a = state.turns.status(&project_key, "watcher:wat_a");
        let watcher_b = state.turns.status(&project_key, "watcher:wat_b");
        if calls.lock().expect("calls").len() >= 2
            && watcher_a.active_turn.is_none()
            && watcher_a.queued.is_empty()
            && watcher_b.active_turn.is_none()
            && watcher_b.queued.is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        calls.lock().expect("calls").len(),
        2,
        "two watcher auto-continues and no follow-up watcher wakes from watcher-origin finals"
    );
    let (_, status) = get_json(
        build_router(Arc::clone(&state)),
        &format!("/api/scopes/{scope_id}/assistant/status"),
    )
    .await;
    assert!(status.get("activeTurn").is_none());
    assert!(status["queued"].as_array().expect("queued").is_empty());
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert!(countdowns.is_empty());
    assert!(
        !stops.values().any(|stop| stop.reason == "dispatch_failed"),
        "queued dispatches must not record dispatch_failed: {stops:?}"
    );
    let main_turns: Vec<_> = store
        .list_turns(&project_key)
        .expect("turns")
        .into_iter()
        .filter(|turn| turn.owner_key == "main" && turn.origin.is_some())
        .collect();
    assert_eq!(main_turns.len(), 2);
    assert!(main_turns
        .iter()
        .all(|turn| turn.status == "completed" && turn.scope_id.is_some()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queued_watcher_disabled_before_dequeue_stops_without_calling_model() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_off", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 300;
    seed_watcher(&state, &scope_id, &profile);

    let busy = state
        .turns
        .start_human(&project_key, "main", None)
        .await
        .expect("hold main conversation");
    let dispatch = tokio::spawn({
        let state = Arc::clone(&state);
        let scope_id = scope_id.clone();
        async move {
            dispatch_watcher_auto_continue(&state, &scope_id, "wat_off", "Keep going").await;
        }
    });
    wait_for_queued_turns(&state, &project_key, "main", 1).await;
    store
        .set_watcher_scope_enabled(&scope_id, "wat_off", false)
        .expect("disable queued watcher");
    busy.finish("completed", None);
    drop(busy);
    dispatch.await.expect("dispatch join");

    assert!(calls.lock().expect("calls").is_empty());
    let (_, stops) = state.watcher_presence.snapshot(&scope_id);
    assert_eq!(stops["wat_off"].reason, "disabled");
    assert!(store
        .get_assistant_session(&project_key)
        .expect("session")
        .is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn human_turn_preempts_active_and_queued_watcher_auto_continues() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![Ok("Human answer.".to_owned())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");

    let active = state
        .turns
        .acquire_queued(
            &project_key,
            "main",
            Some("watcher:wat_a"),
            agent::turns::OwnerKind::Watcher,
        )
        .await
        .expect("active watcher lease");
    let queued = tokio::spawn({
        let state = Arc::clone(&state);
        let project_key = project_key.clone();
        async move {
            state
                .turns
                .acquire_queued(
                    &project_key,
                    "main",
                    Some("watcher:wat_b"),
                    agent::turns::OwnerKind::Watcher,
                )
                .await
        }
    });
    wait_for_queued_turns(&state, &project_key, "main", 1).await;

    let human = tokio::spawn({
        let app = app.clone();
        let scope_id = scope_id.clone();
        async move {
            call(
                app,
                assistant_request(
                    &format!("/api/scopes/{scope_id}/assistant"),
                    "target",
                    "Human takes over",
                    Vec::new(),
                ),
            )
            .await
        }
    });
    for _ in 0..300 {
        if active.cancel_token().is_cancelled() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        active.cancel_token().is_cancelled(),
        "human preempts the active watcher turn"
    );
    match queued.await.expect("queued join") {
        Err(agent::turns::TurnCancelReason::Human) => {}
        _ => panic!("queued watcher should be cancelled by the human turn"),
    }
    let (_, stops) = state.watcher_presence.snapshot(&scope_id);
    assert_eq!(stops["wat_a"].reason, "human");
    assert_eq!(stops["wat_b"].reason, "human");
    assert!(
        !human.is_finished(),
        "human waits for the cancelled watcher release"
    );

    active.finish("interrupted", Some("human takeover"));
    drop(active);
    let response = human.await.expect("human join");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await["turnId"]
            .as_str()
            .map(|id| id.starts_with("trn_")),
        Some(true)
    );
    assert_eq!(calls.lock().expect("calls").len(), 1);

    let main_id = store
        .get_assistant_session(&project_key)
        .expect("session")
        .expect("main session")
        .id;
    let messages = store
        .list_assistant_messages(&main_id, 20)
        .expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].content, "Human takes over");
    assert!(messages.iter().all(|message| message.origin.is_none()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn turn_id_and_status_routes_expose_and_cancel_specific_turns() {
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
    })));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");

    let response = call(
        app.clone(),
        assistant_request(
            &format!("/api/scopes/{scope_id}/assistant"),
            "target",
            "Record my turn",
            Vec::new(),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let answered = body_json(response).await;
    let turn_id = answered["turnId"]
        .as_str()
        .expect("response turn id")
        .to_owned();
    assert!(turn_id.starts_with("trn_"));
    let assistant_seq = answered["assistantSeq"].as_i64().expect("assistant seq");
    let stored = store
        .get_turn(&turn_id)
        .expect("get turn")
        .expect("stored turn");
    assert_eq!(stored.status, "completed");
    let expected_scope = format!("s{assistant_seq}");
    assert_eq!(stored.scope_id.as_deref(), Some(expected_scope.as_str()));
    assert_eq!(
        stored.assistant_session_id,
        answered["sessionId"].as_str().map(str::to_owned)
    );

    let (status, events) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/scopes/s{assistant_seq}/events"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(events["turnId"], turn_id);
    let (status, assistant_status) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/status"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(assistant_status.get("activeTurn").is_none());
    assert!(assistant_status["queued"]
        .as_array()
        .expect("queued")
        .is_empty());

    let active = state
        .turns
        .acquire_queued(
            &project_key,
            "main",
            Some("watcher:wat_a"),
            agent::turns::OwnerKind::Watcher,
        )
        .await
        .expect("active watcher turn");
    let queued = tokio::spawn({
        let state = Arc::clone(&state);
        let project_key = project_key.clone();
        async move {
            state
                .turns
                .acquire_queued(
                    &project_key,
                    "main",
                    Some("watcher:wat_b"),
                    agent::turns::OwnerKind::Watcher,
                )
                .await
        }
    });
    wait_for_queued_turns(&state, &project_key, "main", 1).await;
    let (_, assistant_status) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/status"),
    )
    .await;
    assert_eq!(assistant_status["activeTurn"]["id"], active.id());
    let queued_id = assistant_status["queued"][0]["id"]
        .as_str()
        .expect("queued id")
        .to_owned();
    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/turns/{queued_id}/cancel"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["cancelled"], true);
    match queued.await.expect("queued join") {
        Err(agent::turns::TurnCancelReason::User) => {}
        _ => panic!("queued target should be cancelled"),
    }
    assert!(!active.cancel_token().is_cancelled());

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/turns/{}/cancel", active.id()),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["cancelled"], true);
    assert!(active.cancel_token().is_cancelled());
    active.finish("interrupted", None);
    drop(active);

    let response = call(
        app,
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/turns/trn_missing/cancel"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&dir);
}
