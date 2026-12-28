use super::*;

#[tokio::test]
async fn watcher_auto_continue_dispatches_with_origin_after_countdown() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        Ok(
            "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[]}"
                .to_owned(),
        ),
        Ok("Auto continued.".to_owned()),
        Ok("{\"verdict\":\"complete\",\"rationale\":\"Goal complete\",\"findings\":[]}".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_auto", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 0;
    seed_watcher(&state, &scope_id, &profile);

    let response = call(
        app.clone(),
        assistant_request(
            &format!("/api/scopes/{scope_id}/assistant"),
            "target",
            "Work on the goal",
            Vec::new(),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ok"], true);

    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let session_key = session_scope_key(&scope);
    let main_id = store
        .get_assistant_session(&session_key)
        .expect("session")
        .expect("main session")
        .id;
    let mut messages = Vec::new();
    let mut turns;
    for _ in 0..250 {
        messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        let calls_now = calls.lock().expect("calls").len();
        turns = store
            .get_watcher_scope_state(&scope_id, "wat_auto")
            .expect("state")
            .map(|row| row.consecutive_turns)
            .unwrap_or(0);
        if messages.len() == 4 && messages[3].status == "complete" && calls_now == 4 && turns == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(
        messages.len(),
        4,
        "auto-continue adds one user and one assistant turn"
    );
    let recorded = calls.lock().expect("calls").clone();
    assert_eq!(
        recorded.len(),
        4,
        "main answer, watcher wake, auto-continue answer, follow-up wake"
    );
    assert!(
        recorded[2].1.contains("Keep going"),
        "auto-continue sends nextPrompt through the normal answer path: {}",
        recorded[2].1
    );
    assert_eq!(messages[2].role, "user");
    assert_eq!(messages[2].content, "Keep going");
    assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_auto"));
    assert_eq!(messages[3].role, "assistant");
    assert_eq!(messages[3].content, "Auto continued.");
    assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_auto"));
    assert_eq!(
        messages[0].origin, None,
        "the human turn has no origin stamp"
    );
    assert_eq!(messages[1].origin, None);

    let row = store
        .get_watcher_scope_state(&scope_id, "wat_auto")
        .expect("state")
        .expect("row");
    assert_eq!(
        row.consecutive_turns, 2,
        "watcher-origin continuations keep the streak so the cap can fire"
    );
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("complete")));

    let (status, watchers) =
        get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
    assert_eq!(status, StatusCode::OK);
    let rows = watchers["watchers"].as_array().expect("watchers");
    assert!(
        rows[0].get("countdown").is_none(),
        "countdown cleared after dispatch"
    );
    assert!(rows[0].get("stop").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_auto_continue_dispatches_nudge_with_origin_after_countdown() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        Ok(
            "{\"verdict\":\"nudge\",\"rationale\":\"Warnings need review\",\
                 \"nextPrompt\":\"Review the warnings\",\
                 \"findings\":[{\"key\":\"warn-1\",\"severity\":\"warn\",\
                 \"title\":\"Open warning\",\"detail\":\"Needs review\"}]}"
                .to_owned(),
        ),
        Ok("Nudge continued.".to_owned()),
        Ok("{\"verdict\":\"complete\",\"rationale\":\"Goal complete\",\"findings\":[]}".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_nudge", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 0;
    seed_watcher(&state, &scope_id, &profile);

    let response = call(
        app.clone(),
        assistant_request(
            &format!("/api/scopes/{scope_id}/assistant"),
            "target",
            "Work on the goal",
            Vec::new(),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ok"], true);

    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let session_key = session_scope_key(&scope);
    let main_id = store
        .get_assistant_session(&session_key)
        .expect("session")
        .expect("main session")
        .id;
    let mut messages = Vec::new();
    let mut turns;
    for _ in 0..250 {
        messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        turns = store
            .get_watcher_scope_state(&scope_id, "wat_nudge")
            .expect("state")
            .map(|row| row.consecutive_turns)
            .unwrap_or(0);
        if messages.len() == 4
            && messages[3].status == "complete"
            && calls.lock().expect("calls").len() == 4
            && turns == 2
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 4, "a nudge can auto-continue");
    assert_eq!(
        calls.lock().expect("calls").len(),
        4,
        "main answer, nudge wake, auto-continue answer, follow-up wake"
    );
    assert!(
        calls.lock().expect("calls")[2]
            .1
            .contains("Review the warnings"),
        "auto-continue dispatches the nudge nextPrompt"
    );
    assert_eq!(messages[2].role, "user");
    assert_eq!(messages[2].content, "Review the warnings");
    assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_nudge"));
    assert_eq!(messages[3].role, "assistant");
    assert_eq!(messages[3].content, "Nudge continued.");
    assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_nudge"));
    let (_, listed) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
    let row = &listed["watchers"][0];
    assert!(row.get("countdown").is_none());
    assert!(row.get("stop").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_repeated_auto_prompt_halts_instead_of_continuing() {
    let repeated = Ok(
            "{\"verdict\":\"nudge\",\"rationale\":\"Open gaps remain\",             \"nextPrompt\":\"Continue with graph change review\",\"findings\":[]}"
                .to_owned(),
        );
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        repeated.clone(),
        Ok("Auto continued.".to_owned()),
        repeated,
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_repeat", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 0;
    seed_watcher(&state, &scope_id, &profile);

    let response = call(
        app.clone(),
        assistant_request(
            &format!("/api/scopes/{scope_id}/assistant"),
            "target",
            "Work on the goal",
            Vec::new(),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ok"], true);

    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let session_key = session_scope_key(&scope);
    let main_id = store
        .get_assistant_session(&session_key)
        .expect("session")
        .expect("main session")
        .id;
    let mut messages = Vec::new();
    let mut turns;
    for _ in 0..250 {
        messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        turns = store
            .get_watcher_scope_state(&scope_id, "wat_repeat")
            .expect("state")
            .map(|row| row.consecutive_turns)
            .unwrap_or(0);
        if messages.len() == 4
            && messages[3].status == "complete"
            && calls.lock().expect("calls").len() == 4
            && turns == 2
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    assert_eq!(
        calls.lock().expect("calls").len(),
        4,
        "the repeated prompt must not dispatch another automatic turn"
    );
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[2].content, "Continue with graph change review");
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_repeat")
        .expect("state")
        .expect("row");
    assert_eq!(row.consecutive_turns, 2);
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("repeated the same next prompt")));

    let _ = std::fs::remove_dir_all(&dir);
}
