use super::*;

#[tokio::test]
async fn watcher_session_chat_is_read_only_unstamped_and_events_resolve_owner() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Read-only chat reply.".to_owned()),
        Err("provider is down".to_owned()),
        Ok("{\"verdict\":\"continue\",\"rationale\":\"Still working\",\"findings\":[]}".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let profile = watcher_profile("wat_chat", "builtin", "nudge", 5);
    seed_watcher(&state, &scope_id, &profile);
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let session_key = session_scope_key(&scope);

    let (status, empty) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["watcherId"], "wat_chat");
    assert!(empty["session"].is_null());
    assert_eq!(empty["messages"].as_array().expect("messages").len(), 0);
    assert!(empty["agentSession"].is_null());

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/chat"),
            json!({ "message": "  What is left?  " }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let chat = body_json(response).await;
    assert_eq!(chat["ok"], true);
    assert_eq!(chat["watcherId"], "wat_chat");
    let messages = chat["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "What is left?");
    assert!(
        messages[0].get("origin").is_none(),
        "direct human chat is unstamped"
    );
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["content"], "Read-only chat reply.");
    assert!(
        messages[1].get("origin").is_none(),
        "direct chat replies stay unstamped"
    );
    assert_eq!(chat["agentSession"]["status"], "completed");
    let chat_agent_id = chat["agentSession"]["id"]
        .as_str()
        .expect("agent session id")
        .to_owned();
    let chat_assistant_id = chat["session"]["id"]
        .as_str()
        .expect("assistant session id")
        .to_owned();

    let recorded = calls.lock().expect("calls").clone();
    assert_eq!(recorded.len(), 1);
    assert!(
        recorded[0].0.contains("Watcher chat role"),
        "direct chat uses the read-only chat system prompt: {}",
        recorded[0].0
    );
    assert!(
        !recorded[0].0.contains("Verdict response contract"),
        "direct chat must not request a JSON verdict"
    );
    assert!(
        recorded[0].1.contains("What is left?"),
        "direct chat question reaches the model: {}",
        recorded[0].1
    );

    let watcher_session = store
        .get_assistant_session_for_owner(&session_key, "watcher:wat_chat")
        .expect("read")
        .expect("watcher session");
    assert_eq!(watcher_session.id, chat_assistant_id);
    let state_row = store
        .get_watcher_scope_state(&scope_id, "wat_chat")
        .expect("state")
        .expect("row");
    assert_eq!(
        state_row.consecutive_turns, 0,
        "direct chat does not count as a watcher turn"
    );
    assert_eq!(state_row.last_session_id, None);
    assert!(store
        .list_open_findings(&scope_id, Some("wat_chat"))
        .expect("findings")
        .is_empty());

    // The events route must read the owner's conversation, not the main session.
    store
        .append_agent_event(
            &chat_assistant_id,
            "s2",
            "Observation",
            None,
            r#"{"note":"watcher-only"}"#,
        )
        .expect("append watcher event");
    let (status, events) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(events["scope"]["sessionId"], chat_assistant_id);
    assert!(events["events"]
        .as_array()
        .expect("events")
        .iter()
        .any(|event| event["payload"]["note"] == "watcher-only"));

    // A failed chat turn interrupts its placeholder, marks the mapped row failed and
    // still leaves watcher findings/state untouched.
    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/chat"),
            json!({ "message": "Fail please" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let (status, failed) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let messages = failed["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[2]["content"], "Fail please");
    assert!(messages[2].get("origin").is_none());
    assert_eq!(messages[3]["status"], "interrupted");
    assert!(!messages[3]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .is_empty());
    assert!(messages[3].get("origin").is_none());
    assert_eq!(failed["agentSession"]["status"], "failed");
    assert!(store
        .list_open_findings(&scope_id, Some("wat_chat"))
        .expect("findings")
        .is_empty());
    assert_eq!(
        store
            .get_watcher_scope_state(&scope_id, "wat_chat")
            .expect("state")
            .expect("row")
            .consecutive_turns,
        0
    );

    // The default projection follows the newest turn while an explicit scope id
    // still exposes the earlier archived turn from the same owner session.
    let (status, newest) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(newest["scopeId"], "s4");
    let (status, older_scope) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events?scopeId=s2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(older_scope["scopeId"], "s2");
    assert!(older_scope["events"]
        .as_array()
        .expect("events")
        .iter()
        .any(|event| event["payload"]["note"] == "watcher-only"));
    let (status, invalid_scope) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events?scopeId=bad"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(invalid_scope["error"].is_string());

    // Automatic watcher wakes keep the owner origin and share the same transcript.
    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = body_json(response).await;
    assert_eq!(run["verdict"], "continue");
    let (status, after_run) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let messages = after_run["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 6);
    assert_eq!(messages[4]["origin"], "watcher:wat_chat");
    assert_eq!(messages[5]["origin"], "watcher:wat_chat");
    assert_eq!(after_run["agentSession"]["status"], "completed");
    let (status, latest_after_run) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(latest_after_run["scopeId"], "s6");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queued_human_inputs_wait_for_active_turn_then_run_fifo_and_hydrate_pending() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Queued one done.".to_owned()),
        Ok("Queued two done.".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");
    let busy = state
        .turns
        .start_human(&project_key, "main", None)
        .await
        .expect("hold main conversation");

    let mut ids = Vec::new();
    for text in ["Queued one", "Queued two"] {
        let response = call(
            app.clone(),
            assistant_loop_request(
                &format!("/api/scopes/{scope_id}/assistant/inbox"),
                text,
                Some("queue"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true);
        ids.push(
            body["pending"]["id"]
                .as_str()
                .expect("pending id")
                .to_owned(),
        );
    }
    let (status, snapshot) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/session"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pending = snapshot["pending"].as_array().expect("pending array");
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0]["text"], "Queued one");
    assert_eq!(pending[1]["text"], "Queued two");
    assert_eq!(pending[0]["delivery"], "queue");
    assert_ne!(ids[0], ids[1]);

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(
        calls.lock().expect("calls").is_empty(),
        "queued inputs must not start while the active turn holds the lease"
    );

    busy.finish("completed", None);
    drop(busy);
    let session = store
        .get_or_create_assistant_session(&project_key)
        .expect("session");
    let mut messages = Vec::new();
    for _ in 0..300 {
        messages = store
            .list_assistant_messages(&session.id, 20)
            .expect("messages");
        if messages.len() == 4
            && messages
                .iter()
                .filter(|message| message.role == "assistant" && message.status == "complete")
                .count()
                == 2
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 4, "both queued prompts archive turns");
    assert_eq!(messages[0].content, "Queued one");
    assert_eq!(messages[1].content, "Queued one done.");
    assert_eq!(messages[2].content, "Queued two");
    assert_eq!(messages[3].content, "Queued two done.");
    assert_eq!(calls.lock().expect("calls").len(), 2);
    let (_, after) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/session"),
    )
    .await;
    assert!(
        after.get("pending").is_none()
            || after["pending"]
                .as_array()
                .is_some_and(|items| items.is_empty())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn pending_inbox_can_be_cancelled_without_calling_the_model() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let busy = state
        .turns
        .start_human(&project_key, "main", None)
        .await
        .expect("hold main conversation");
    let response = call(
        app.clone(),
        assistant_loop_request(
            &format!("/api/scopes/{scope_id}/assistant/inbox"),
            "Cancel this prompt",
            Some("queue"),
        ),
    )
    .await;
    let body = body_json(response).await;
    let item_id = body["pending"]["id"].as_str().expect("pending id");
    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/assistant/inbox/{item_id}/cancel"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["cancelled"], true);
    busy.finish("completed", None);
    drop(busy);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(calls.lock().expect("calls").is_empty());
    let (_, snapshot) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/assistant/session"),
    )
    .await;
    assert!(
        snapshot.get("pending").is_none()
            || snapshot["pending"]
                .as_array()
                .is_some_and(|items| items.is_empty())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn opencode_subagent_events_fall_back_to_the_main_archive() {
    let (state, _root, dir) = assistant_store_state(None);
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let session_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");
    let main_session = store
        .get_or_create_assistant_session(&session_key)
        .expect("main session");
    store
        .open_agent_scope("s2.1", &main_session.id, 2, Some("s2"), "build", "child")
        .expect("child scope");
    store
        .append_agent_event(
            &main_session.id,
            "s2.1",
            "Observation",
            None,
            r#"{"note":"child-event"}"#,
        )
        .expect("append child event");
    store
        .register_agent_session(&fnscope_store::AgentSession {
            id: "fs_child".to_owned(),
            project_scope_id: scope_id.clone(),
            session_kind: "subagent".to_owned(),
            parent_session_id: None,
            parent_action_id: Some("call_1".to_owned()),
            owner_key: Some("subagent:ses_child".to_owned()),
            engine_id: "opencode".to_owned(),
            external_session_id: Some("ses_child".to_owned()),
            event_scope_id: "s2.1".to_owned(),
            label: "Run tsc and jest".to_owned(),
            interaction_mode: "read_only".to_owned(),
            model: None,
            thinking: None,
            status: "completed".to_owned(),
            created_at: "2027-01-01T01:17:58Z".to_owned(),
            updated_at: "2027-01-01T01:18:00Z".to_owned(),
        })
        .expect("register child session");

    let (status, payload) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/sessions/fs_child/events"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["scope"]["sessionId"], main_session.id);
    assert_eq!(payload["scopeId"], "s2.1");
    assert!(payload["events"]
        .as_array()
        .expect("events")
        .iter()
        .any(|event| event["payload"]["note"] == "child-event"));
    let _ = std::fs::remove_dir_all(&dir);
}
