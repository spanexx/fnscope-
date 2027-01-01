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
        if messages.len() == 4 && messages[3].status == "complete" && calls_now == 3 && turns == 1 {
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
        3,
        "main answer, watcher wake, auto-continue answer; watcher-origin finals never re-wake watchers"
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
        row.consecutive_turns, 1,
        "the watcher-origin auto-continue ends the chain without a follow-up wake"
    );
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("continue")));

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
            && calls.lock().expect("calls").len() == 3
            && turns == 1
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 4, "a nudge can auto-continue");
    assert_eq!(
        calls.lock().expect("calls").len(),
        3,
        "main answer, nudge wake, auto-continue answer; no follow-up watcher wake"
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
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![repeated.clone(), repeated]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    // The test simulates two seals back-to-back to exercise halt detection.
    state
        .watcher_budget
        .write()
        .expect("budget policy")
        .min_interval_seconds = 0;
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_repeat", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 30;
    seed_watcher(&state, &scope_id, &profile);
    let scope = state.registry.scope(&scope_id).expect("scope").clone();

    wake_watchers_after_final(&state, &scope, "First seal.").await;
    wake_watchers_after_final(&state, &scope, "Second seal.").await;

    assert_eq!(
        calls.lock().expect("calls").len(),
        2,
        "each seal wakes the watcher once and the repeated prompt halts the second"
    );
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_repeat")
        .expect("state")
        .expect("row");
    assert_eq!(row.consecutive_turns, 2);
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("repeated the same next prompt")));
    let findings = store
        .list_open_findings(&scope_id, Some("wat_repeat"))
        .expect("findings");
    assert!(findings.iter().any(|finding| {
        finding.finding_key == watchers::REPEATED_PROMPT_KEY && finding.severity == "error"
    }));
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert!(
        countdowns.is_empty(),
        "the repeated-prompt halt drains the countdown"
    );
    assert_eq!(stops["wat_repeat"].reason, "halt");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_reworded_prompt_with_same_findings_halts_no_progress() {
    let first = "{\"verdict\":\"nudge\",\"rationale\":\"Still open\",\
                 \"nextPrompt\":\"Fix the remaining warning one\",\
                 \"findings\":[{\"key\":\"stale-warn\",\"severity\":\"warn\",\
                 \"title\":\"Same warning\",\"detail\":\"Nothing changed\"}]}";
    let second = "{\"verdict\":\"nudge\",\"rationale\":\"Still open\",\
                  \"nextPrompt\":\"Fix the remaining warning two\",\
                  \"findings\":[{\"key\":\"stale-warn\",\"severity\":\"warn\",\
                  \"title\":\"Same warning\",\"detail\":\"Nothing changed\"}]}";
    let (assistant, _replies, calls) =
        ScriptedAssistant::new(vec![Ok(first.to_owned()), Ok(second.to_owned())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    // The test simulates two seals back-to-back to exercise no-progress halt detection.
    state
        .watcher_budget
        .write()
        .expect("budget policy")
        .min_interval_seconds = 0;
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_reword", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 30;
    seed_watcher(&state, &scope_id, &profile);
    let scope = state.registry.scope(&scope_id).expect("scope").clone();

    wake_watchers_after_final(&state, &scope, "First seal.").await;
    wake_watchers_after_final(&state, &scope, "Second seal.").await;

    assert_eq!(calls.lock().expect("calls").len(), 2);
    let findings = store
        .list_open_findings(&scope_id, Some("wat_reword"))
        .expect("findings");
    assert!(
        findings.iter().any(|finding| {
            finding.finding_key == watchers::NO_PROGRESS_KEY && finding.severity == "error"
        }),
        "expected no-progress finding in {findings:?}"
    );
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_reword")
        .expect("state")
        .expect("row");
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("same findings")));
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert!(countdowns.is_empty());
    assert_eq!(stops["wat_reword"].reason, "halt");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_unchanged_findings_halt_automatic_continuation() {
    let stale = "{\"verdict\":\"nudge\",\"rationale\":\"Still open\",\
                  \"nextPrompt\":\"Fix the remaining warning\",\
                  \"findings\":[{\"key\":\"stale-warn\",\"severity\":\"warn\",\
                  \"title\":\"Same warning\",\"detail\":\"Nothing changed\"}]}";
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![Ok(stale.to_owned())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let mut profile = watcher_profile("wat_brake", "builtin", "auto_continue", 5);
    profile.countdown_seconds = 0;
    seed_watcher(&state, &scope_id, &profile);
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let now = "2026-12-28T00:00:00Z".to_owned();
    let deterministic =
        watchers::run_checks(&store, std::path::Path::new(&scope.scan_root), &profile)
            .expect("deterministic checks");
    let mut previous: Vec<fnscope_store::OpenFinding> = deterministic
        .iter()
        .map(|item| fnscope_store::OpenFinding {
            project_scope_id: scope_id.clone(),
            watcher_id: "wat_brake".to_owned(),
            finding_key: item.key.clone(),
            severity: item.severity.clone(),
            title: item.title.clone(),
            detail: item.detail.clone(),
            created_at: now.clone(),
            resolved_at: None,
        })
        .collect();
    previous.push(fnscope_store::OpenFinding {
        project_scope_id: scope_id.clone(),
        watcher_id: "wat_brake".to_owned(),
        finding_key: "stale-warn".to_owned(),
        severity: "warn".to_owned(),
        title: "Same warning".to_owned(),
        detail: "Nothing changed".to_owned(),
        created_at: now.clone(),
        resolved_at: None,
    });
    store
        .upsert_open_findings(&scope_id, "wat_brake", &previous)
        .expect("seed previous findings");

    wake_watchers_after_final(&state, &scope, "The turn sealed clean.").await;

    assert_eq!(
        calls.lock().expect("calls").len(),
        1,
        "only the watcher wake runs; no auto-continue is dispatched"
    );
    let findings = store
        .list_open_findings(&scope_id, Some("wat_brake"))
        .expect("findings");
    assert!(
        findings.iter().any(|finding| {
            finding.finding_key == watchers::NO_PROGRESS_KEY && finding.severity == "error"
        }),
        "expected no-progress finding in {findings:?}"
    );
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_brake")
        .expect("state")
        .expect("row");
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("same findings")));
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert!(
        countdowns.is_empty(),
        "no countdown after the no-progress brake"
    );
    assert_eq!(stops["wat_brake"].reason, "halt");

    let _ = std::fs::remove_dir_all(&dir);
}
