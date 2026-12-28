use super::*;

#[tokio::test]
async fn watcher_wakes_once_after_clean_final_and_findings_survive_reload() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok("{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[{\"key\":\"goal-open\",\
                 \"severity\":\"warn\",\"title\":\"Goal still open\",\"detail\":\"Finish item two\"}]}"
                .to_owned()),
        ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let profile = watcher_profile("wat_goal", "builtin", "nudge", 5);
    seed_watcher(&state, &scope_id, &profile);
    // A human ask starts a fresh streak, so the previous count must reset.
    store
        .record_watcher_scope_run(&scope_id, "wat_goal", Some("stale"), 2, Some("old"))
        .expect("seed previous turns");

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
    for _ in 0..250 {
        let calls_now = calls.lock().expect("calls").len();
        let row = store
            .get_watcher_scope_state(&scope_id, "wat_goal")
            .expect("state");
        if calls_now >= 2 && row.is_some_and(|row| row.consecutive_turns == 1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let recorded = calls.lock().expect("calls").clone();
    assert_eq!(recorded.len(), 2, "one main turn and one watcher wake");
    assert!(
        recorded[1].0.contains("Watch supervisor role"),
        "standing instructions belong in the ambient system slot: {}",
        recorded[1].0
    );
    assert!(
        recorded[1].1.contains("sealed clean") || recorded[1].1.contains("Watcher"),
        "watcher question reaches the model: {}",
        recorded[1].1
    );

    let row = store
        .get_watcher_scope_state(&scope_id, "wat_goal")
        .expect("state")
        .expect("row");
    assert_eq!(row.consecutive_turns, 1, "human turn reset the streak");
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("continue")));
    let agent_session_id = row
        .last_session_id
        .clone()
        .expect("watcher session recorded");
    let agent_session = store
        .get_agent_session(&scope_id, &agent_session_id)
        .expect("agent session")
        .expect("watcher row");
    assert_eq!(agent_session.session_kind, "watcher");
    assert_eq!(agent_session.owner_key.as_deref(), Some("watcher:wat_goal"));
    assert_eq!(agent_session.status, "completed");

    let scope = state.registry.scope(&scope_id).expect("scope");
    let assistant_session = store
        .get_assistant_session_for_owner(&session_scope_key(&scope), "watcher:wat_goal")
        .expect("assistant session")
        .expect("persistent watcher conversation");
    let messages = store
        .list_assistant_messages(&assistant_session.id, 20)
        .expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].status, "complete");
    assert_eq!(messages[0].origin.as_deref(), Some("watcher:wat_goal"));
    assert_eq!(messages[1].origin.as_deref(), Some("watcher:wat_goal"));

    let (status, findings) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/findings?watcher=wat_goal"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rows = findings["findings"].as_array().expect("findings array");
    assert!(
        rows.iter().all(|row| row["watcherId"] == "wat_goal"),
        "the watcher filter must not leak another watcher's findings: {rows:?}"
    );
    let goal_open = rows
        .iter()
        .find(|row| row["key"] == "goal-open")
        .expect("model finding persisted");
    assert_eq!(goal_open["severity"], "warn");
    assert_eq!(goal_open["title"], "Goal still open");
    assert_eq!(goal_open["detail"], "Finish item two");

    // A fresh handle to the same database still sees the open finding.
    let reopened = fnscope_store::Store::open(dir.join("fnscope.db")).expect("reopen store");
    let persisted = reopened
        .list_open_findings(&scope_id, Some("wat_goal"))
        .expect("persisted findings");
    assert_eq!(
        persisted.len(),
        rows.len(),
        "reload returns the same open finding set"
    );
    assert!(persisted
        .iter()
        .any(|finding| finding.finding_key == "goal-open"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn slow_watcher_wake_does_not_hold_the_completed_main_turn() {
    let watcher_started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let backend = Arc::new(BlockingWatcherAssistant {
        watcher_started: Arc::clone(&watcher_started),
        release: Arc::clone(&release),
    });
    let guard = WatcherReleaseGuard {
        release: Arc::clone(&release),
    };
    let (state, _root, dir) = assistant_store_state(Some(backend));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let profile = watcher_profile("wat_slow", "builtin", "nudge", 5);
    seed_watcher(&state, &scope_id, &profile);

    let first = tokio::time::timeout(
        Duration::from_secs(3),
        call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "First question",
                Vec::new(),
            ),
        ),
    )
    .await
    .expect("assistant response must not wait for a blocked watcher wake");
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(body_json(first).await["ok"], true);

    for _ in 0..100 {
        if watcher_started.load(std::sync::atomic::Ordering::SeqCst) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        watcher_started.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the detached watcher wake should be running"
    );

    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let main_key = session_scope_key(&scope);
    assert!(
        state.turns.status(&main_key, "main").active_turn.is_none(),
        "the first turn must release its main lease before watcher wakes finish"
    );

    let second = tokio::time::timeout(
        Duration::from_secs(3),
        call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Second question",
                Vec::new(),
            ),
        ),
    )
    .await
    .expect("second assistant response must not wait for a blocked watcher wake");
    assert_eq!(second.status(), StatusCode::OK);

    guard.release();
    for _ in 0..200 {
        let watcher_lane = state.turns.status(&main_key, "watcher:wat_slow");
        if watcher_started.load(std::sync::atomic::Ordering::SeqCst) >= 2
            && watcher_lane.active_turn.is_none()
            && watcher_lane.queued.is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        watcher_started.load(std::sync::atomic::Ordering::SeqCst) >= 2,
        "both completed seals should wake the watcher"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn overlapping_assistant_turns_return_conflict_before_archiving() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: Arc::clone(&prompts),
    })));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let lease = state
        .turns
        .start_human(&session_scope_key(&scope), "main", None)
        .await
        .expect("pre-acquired session lease");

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
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let store = state.registry.store().expect("store");
    assert!(store
        .get_assistant_session(&session_scope_key(&scope))
        .expect("session lookup")
        .is_none());
    assert!(prompts.lock().expect("prompts").is_empty());

    drop(lease);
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
    assert_eq!(prompts.lock().expect("prompts").len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_turn_limit_blocks_automatic_wake_without_calling_model() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");
    let profile = watcher_profile("wat_cap", "builtin", "nudge", 1);
    seed_watcher(&state, &scope_id, &profile);
    store
        .record_watcher_scope_run(&scope_id, "wat_cap", None, 1, Some("prior"))
        .expect("seed turn cap");

    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    wake_watchers_after_final(&state, &scope, "The turn sealed clean.").await;

    assert!(
        calls.lock().expect("calls").is_empty(),
        "cap must block before any model spend"
    );
    let findings = store
        .list_open_findings(&scope_id, Some("wat_cap"))
        .expect("findings");
    assert!(findings.iter().any(|finding| {
        finding.finding_key == watchers::TURN_LIMIT_KEY && finding.severity == "error"
    }));
    let row = store
        .get_watcher_scope_state(&scope_id, "wat_cap")
        .expect("state")
        .expect("row");
    assert_eq!(
        row.consecutive_turns, 1,
        "a blocked wake must not count a turn"
    );
    assert!(row
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("maxConsecutiveTurns")));

    let _ = std::fs::remove_dir_all(&dir);
}
