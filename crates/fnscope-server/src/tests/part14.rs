use super::*;

#[tokio::test]
async fn watcher_countdown_pauses_on_activity_and_controls_stop_it() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        Ok(
            "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep A going\",\"findings\":[]}"
                .to_owned(),
        ),
        Ok(
            "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep B going\",\"findings\":[]}"
                .to_owned(),
        ),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    for id in ["wat_a", "wat_b"] {
        let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
        profile.countdown_seconds = 30;
        seed_watcher(&state, &scope_id, &profile);
    }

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

    let mut listed = Value::Null;
    for _ in 0..250 {
        let (status, current) =
            get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        if status == StatusCode::OK
            && current["watchers"].as_array().is_some_and(|rows| {
                let enabled: Vec<_> = rows.iter().filter(|row| row["enabled"] == true).collect();
                enabled.len() == 2
                    && enabled
                        .iter()
                        .all(|row| row["countdown"]["state"] == "running")
            })
        {
            listed = current;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let all_rows = listed["watchers"].as_array().expect("watchers");
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|row| row["enabled"] == true)
        .collect();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["countdown"]["state"], "running");
        assert_eq!(row["countdown"]["totalSeconds"], 30);
        let expected_prompt = if row["profile"]["id"] == "wat_a" {
            "Keep A going"
        } else {
            "Keep B going"
        };
        assert_eq!(row["countdown"]["prompt"], expected_prompt);
        let remaining = row["countdown"]["remainingSeconds"]
            .as_i64()
            .expect("remaining seconds");
        assert!(remaining > 0 && remaining <= 30);
        assert!(row.get("stop").is_none());
    }

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/assistant/activity"),
            json!({ "kind": "typing" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let pong = body_json(response).await;
    assert_eq!(pong["ok"], true);
    assert_eq!(pong["paused"], 2, "activity pauses both running countdowns");

    let (_, paused) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
    let all_rows = paused["watchers"].as_array().expect("watchers");
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|row| row["enabled"] == true)
        .collect();
    let mut frozen = None;
    for row in rows {
        assert_eq!(row["countdown"]["state"], "paused");
        assert_eq!(row["stop"]["reason"], "activity");
        let remaining = row["countdown"]["remainingSeconds"]
            .as_i64()
            .expect("remaining seconds");
        assert!(remaining > 0 && remaining <= 30);
        frozen = Some(remaining);
    }
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let (_, still) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
    let paused_row = still["watchers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["profile"]["id"] == "wat_a")
        .expect("wat_a row");
    assert_eq!(
        paused_row["countdown"]["remainingSeconds"].as_i64(),
        frozen,
        "a paused countdown keeps its frozen remaining time"
    );

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_a/countdown"),
            json!({ "action": "resume" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let resumed = body_json(response).await;
    assert_eq!(resumed["countdown"]["state"], "running");
    assert!(
        resumed["countdown"]["remainingSeconds"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_a/countdown"),
            json!({ "action": "take_over" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let taken = body_json(response).await;
    assert_eq!(taken["ok"], true);
    assert_eq!(taken["prompt"], "Keep A going");

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_b/countdown"),
            json!({ "action": "cancel" }),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ok"], true);

    let (_, after) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
    for row in after["watchers"]
        .as_array()
        .expect("watchers")
        .iter()
        .filter(|row| row["enabled"] == true)
    {
        let id = row["profile"]["id"].as_str().expect("id");
        assert!(row.get("countdown").is_none(), "{id} countdown is cleared");
        let expected = if id == "wat_a" {
            "take_over"
        } else {
            "cancelled"
        };
        assert_eq!(row["stop"]["reason"], expected, "{id} wakes the human");
        assert!(!row["stop"]["message"].as_str().unwrap_or("").is_empty());
    }

    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(
        calls.lock().expect("calls").len(),
        3,
        "paused, taken-over and cancelled countdowns never dispatch"
    );

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/assistant/activity"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(body_json(response).await["paused"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_halt_vetoes_other_auto_continue_countdowns() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        Ok(
            "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[]}"
                .to_owned(),
        ),
        Ok("{\"verdict\":\"halt\",\"rationale\":\"Blocking problem\",\
                 \"nextPrompt\":\"Should never run\",\"findings\":[]}"
            .to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    for id in ["wat_continue", "wat_halt"] {
        let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
        profile.countdown_seconds = 0;
        seed_watcher(&state, &scope_id, &profile);
    }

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

    let mut listed = Value::Null;
    for _ in 0..250 {
        let (status, current) =
            get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        if status == StatusCode::OK
            && current["watchers"].as_array().is_some_and(|rows| {
                let enabled: Vec<_> = rows.iter().filter(|row| row["enabled"] == true).collect();
                enabled.len() == 2
                    && enabled.iter().all(|row| {
                        row.get("countdown").is_none() && row["stop"]["reason"] == "halt"
                    })
            })
        {
            listed = current;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let all_rows = listed["watchers"].as_array().expect("watchers");
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|row| row["enabled"] == true)
        .collect();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert!(
            row.get("countdown").is_none(),
            "halt vetoes every countdown"
        );
        assert_eq!(row["stop"]["reason"], "halt");
        assert!(!row["stop"]["message"].as_str().unwrap_or("").is_empty());
    }

    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(
        calls.lock().expect("calls").len(),
        3,
        "a halt from the same seal prevents any auto-continue dispatch"
    );
    let scope = state.registry.scope(&scope_id).expect("scope");
    let main_id = store
        .get_assistant_session(&session_scope_key(&scope))
        .expect("session")
        .expect("main session")
        .id;
    let messages = store
        .list_assistant_messages(&main_id, 20)
        .expect("messages");
    assert_eq!(
        messages.len(),
        2,
        "only the human turn and its answer exist"
    );
    assert!(messages.iter().all(|message| message.origin.is_none()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watchers_wake_in_deterministic_profile_order() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok("Main answer done.".to_owned()),
        Ok("{\"verdict\":\"complete\",\"rationale\":\"first done\",\"findings\":[]}".to_owned()),
        Ok("{\"verdict\":\"complete\",\"rationale\":\"second done\",\"findings\":[]}".to_owned()),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let mut first = watcher_profile("z_first", "builtin", "audit_only", 5);
    first.name = "Order First".to_owned();
    first.created_at = "2026-01-01T00:00:00Z".to_owned();
    first.updated_at = first.created_at.clone();
    let mut second = watcher_profile("a_second", "builtin", "audit_only", 5);
    second.name = "Order Second".to_owned();
    second.created_at = "2026-01-02T00:00:00Z".to_owned();
    second.updated_at = second.created_at.clone();
    // Insert the later watcher first; ordering must follow created_at, then id.
    seed_watcher(&state, &scope_id, &second);
    seed_watcher(&state, &scope_id, &first);
    let store = state.registry.store().expect("store");
    let ids: Vec<String> = store
        .list_watcher_profiles()
        .expect("profiles")
        .into_iter()
        .map(|profile| profile.id)
        .collect();
    let custom: Vec<String> = ids
        .into_iter()
        .filter(|id| !id.starts_with("builtin-"))
        .collect();
    assert_eq!(custom, vec!["z_first".to_owned(), "a_second".to_owned()]);

    let response = call(
        app,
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
    for _ in 0..250 {
        if calls.lock().expect("calls").len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let recorded = calls.lock().expect("calls").clone();
    assert_eq!(recorded.len(), 3, "main turn plus two watcher wakes");
    assert!(recorded[1].0.contains("Order First"), "{:?}", recorded[1].0);
    assert!(
        recorded[2].0.contains("Order Second"),
        "{:?}",
        recorded[2].0
    );

    let _ = std::fs::remove_dir_all(&dir);
}
