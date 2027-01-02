use super::*;

struct SeededTurn {
    session_id: String,
    user_seq: i64,
    assistant_seq: i64,
    turn: fnscope_store::TurnRecord,
    request: assistant::AssistantRequest,
    messages_before: usize,
}

fn seed_turn(
    store: &fnscope_store::Store,
    root: &str,
    status: &str,
    owner_kind: &str,
    origin: Option<&str>,
    resume_entries: usize,
) -> SeededTurn {
    let request = assistant::AssistantRequest {
        question: "continue the interrupted work".to_owned(),
        agent_loop: true,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        origin: origin.map(str::to_owned),
        ..assistant::AssistantRequest::default()
    };
    let session = store
        .get_or_create_assistant_session(root)
        .expect("session");
    let user = store
        .append_assistant_message(
            &session.id,
            "user",
            &request.question,
            "complete",
            None,
            None,
        )
        .expect("user");
    let assistant_status = if status == "suspended" {
        "interrupted"
    } else {
        "interrupted"
    };
    let assistant = store
        .append_assistant_message(
            &session.id,
            "assistant",
            "",
            assistant_status,
            None,
            Some(&user.id),
        )
        .expect("assistant");
    if let Some(origin) = origin {
        store
            .set_assistant_origin(&session.id, user.seq, Some(origin))
            .expect("user origin");
        store
            .set_assistant_origin(&session.id, assistant.seq, Some(origin))
            .expect("assistant origin");
    }
    let turn = store
        .create_turn(root, "main", origin, owner_kind, status)
        .expect("turn");
    let scope_id = format!("s{}", assistant.seq);
    store
        .bind_turn(&turn.id, &session.id, user.seq, assistant.seq, &scope_id)
        .expect("bind");
    store
        .append_durability_journal(
            root,
            Some(&session.id),
            &turn.id,
            crate::agent::recovery::REQUEST_CHECKPOINT_KIND,
            "running",
            &serde_json::json!({
                "request": crate::agent::recovery::RecoveryCheckpoint::from_request(&request),
                "origin": origin,
            }),
        )
        .expect("checkpoint");
    for attempt in 0..resume_entries {
        store
            .append_durability_journal(
                root,
                Some(&session.id),
                &turn.id,
                crate::agent::recovery::RESUME_JOURNAL_KIND,
                "running",
                &serde_json::json!({ "attempt": attempt + 1 }),
            )
            .expect("resume");
    }
    if status == "suspended" {
        store
            .open_agent_scope(
                &scope_id,
                &session.id,
                assistant.seq,
                None,
                "build",
                "Execution Scope",
            )
            .expect("scope");
    }
    let messages_before = store
        .list_assistant_messages(&session.id, 100)
        .expect("messages")
        .len();
    SeededTurn {
        session_id: session.id,
        user_seq: user.seq,
        assistant_seq: assistant.seq,
        turn,
        request,
        messages_before,
    }
}

async fn wait_until<F: Fn() -> bool>(condition: F, label: &str) {
    for _ in 0..200 {
        if condition() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {label}");
}

#[tokio::test]
async fn suspended_turn_stays_parked_after_router_start() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (state, root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: prompts.clone(),
    })));
    let store = state.registry.store().expect("store");
    let seeded = seed_turn(
        &store,
        &root,
        "suspended",
        "watcher",
        Some("watcher:restart"),
        0,
    );
    let _app = build_router(Arc::clone(&state));
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let row = store.get_turn(&seeded.turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "suspended");
    assert_eq!(row.origin.as_deref(), Some("watcher:restart"));
    assert!(prompts.lock().expect("prompts").is_empty());
    let messages = store
        .list_assistant_messages(&seeded.session_id, 100)
        .expect("messages");
    assert_eq!(messages.len(), seeded.messages_before);
    assert_eq!(
        messages
            .iter()
            .find(|message| message.seq == seeded.assistant_seq)
            .expect("assistant")
            .status,
        "interrupted"
    );
    let journal = store
        .list_durability_journal(&seeded.turn.id)
        .expect("journal");
    assert!(journal
        .iter()
        .any(|entry| entry.kind == crate::agent::recovery::REQUEST_CHECKPOINT_KIND));
    assert!(!journal
        .iter()
        .any(|entry| entry.kind == crate::agent::recovery::RESUME_JOURNAL_KIND));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn suspended_routes_surface_checkpoint_and_discard_explicitly() {
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (state, root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: prompts.clone(),
    })));
    let store = state.registry.store().expect("store");
    let seeded = seed_turn(&store, &root, "suspended", "human", None, 0);
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let list = call(
        app.clone(),
        Request::builder()
            .uri(format!("/api/scopes/{scope_id}/turns/suspended"))
            .body(Body::empty())
            .expect("list request"),
    )
    .await;
    assert!(list.status().is_success());
    let payload = body_json(list).await;
    let turns = payload["turns"].as_array().expect("turns array");
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["id"], seeded.turn.id);
    assert_eq!(turns[0]["status"], "suspended");
    assert!(turns[0]["checkpointSummary"]
        .as_str()
        .is_some_and(|summary| summary.contains("continue the interrupted work")));
    let discard = call(
        app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/scopes/{scope_id}/turns/{}/discard",
                seeded.turn.id
            ))
            .body(Body::empty())
            .expect("discard request"),
    )
    .await;
    assert!(discard.status().is_success());
    let row = store.get_turn(&seeded.turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "cancelled");
    assert!(prompts.lock().expect("prompts").is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn user_stopped_interrupted_turn_is_not_auto_resumed() {
    let (state, root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
    })));
    let store = state.registry.store().expect("store");
    let seeded = seed_turn(&store, &root, "interrupted", "human", None, 0);
    let _app = build_router(Arc::clone(&state));
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let row = store.get_turn(&seeded.turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "interrupted");
    let messages = store
        .list_assistant_messages(&seeded.session_id, 100)
        .expect("messages");
    assert_eq!(messages.len(), seeded.messages_before);
    assert_eq!(
        messages
            .iter()
            .find(|message| message.seq == seeded.assistant_seq)
            .expect("assistant")
            .status,
        "interrupted"
    );
    let journal = store
        .list_durability_journal(&seeded.turn.id)
        .expect("journal");
    assert!(!journal
        .iter()
        .any(|entry| entry.kind == crate::agent::recovery::RESUME_JOURNAL_KIND));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resumed_turn_sidecar_failure_retries_then_completes() {
    let (state, root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
    })));
    let store = state.registry.store().expect("store");
    let scope_id = state.registry.default_scope();
    let seeded = seed_turn(&store, &root, "suspended", "human", None, 1);
    let session = store
        .get_assistant_session(&root)
        .expect("session")
        .expect("row");
    let messages = store
        .list_assistant_messages(&seeded.session_id, 100)
        .expect("messages");
    let archived = crate::assistant_helpers::ArchivedAsk {
        session_id: seeded.session_id.clone(),
        user_seq: seeded.user_seq,
        assistant_seq: seeded.assistant_seq,
        session,
        messages,
    };
    let lease = state
        .turns
        .resume_suspended(&seeded.turn)
        .expect("resumed lease");
    let error = anyhow::Error::new(crate::agent::sidecar_errors::SidecarUnavailable::new(
        "connection refused",
    ));
    assert!(crate::agent::recovery::handle_sidecar_failure(
        &state,
        &scope_id,
        &seeded.request,
        &archived,
        &lease,
        &error,
    ));
    drop(lease);
    let turn_id = seeded.turn.id.clone();
    wait_until(
        || {
            store
                .get_turn(&turn_id)
                .ok()
                .flatten()
                .is_some_and(|turn| turn.status == "completed")
        },
        "sidecar retry completion",
    )
    .await;
    let turns = store.list_turns(&root).expect("turns");
    assert_eq!(turns.len(), 1);
    let messages = store
        .list_assistant_messages(&seeded.session_id, 100)
        .expect("messages");
    assert_eq!(messages.len(), seeded.messages_before);
    let assistant = messages
        .iter()
        .find(|message| message.seq == seeded.assistant_seq)
        .expect("assistant");
    assert_eq!(assistant.status, "complete");
    let journal = store.list_durability_journal(&turn_id).expect("journal");
    assert!(
        journal.len() <= 1,
        "completed turn must prune retry and request checkpoint rows"
    );
    assert!(journal
        .iter()
        .all(|entry| entry.kind != crate::agent::recovery::REQUEST_CHECKPOINT_KIND));
    assert!(journal
        .iter()
        .all(|entry| entry.kind != crate::agent::recovery::RESUME_JOURNAL_KIND));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resumed_turn_sidecar_failure_is_terminal_after_attempt_limit() {
    let (state, root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
        prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
    })));
    let store = state.registry.store().expect("store");
    let scope_id = state.registry.default_scope();
    let limit = crate::agent::recovery::MAX_SIDECAR_RETRY_ATTEMPTS;
    let seeded = seed_turn(&store, &root, "suspended", "human", None, limit);
    let session = store
        .get_assistant_session(&root)
        .expect("session")
        .expect("row");
    let messages = store
        .list_assistant_messages(&seeded.session_id, 100)
        .expect("messages");
    let archived = crate::assistant_helpers::ArchivedAsk {
        session_id: seeded.session_id.clone(),
        user_seq: seeded.user_seq,
        assistant_seq: seeded.assistant_seq,
        session,
        messages,
    };
    let lease = state
        .turns
        .resume_suspended(&seeded.turn)
        .expect("resumed lease");
    let error = anyhow::Error::new(crate::agent::sidecar_errors::SidecarUnavailable::new(
        "connection refused",
    ));
    assert!(crate::agent::recovery::handle_sidecar_failure(
        &state,
        &scope_id,
        &seeded.request,
        &archived,
        &lease,
        &error,
    ));
    drop(lease);
    let row = store.get_turn(&seeded.turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "failed");
    assert!(row
        .error
        .as_deref()
        .is_some_and(|error| error.contains("will not be retried against the sidecar")));
    let assistant = store
        .get_assistant_message(&seeded.session_id, seeded.assistant_seq)
        .expect("message")
        .expect("row");
    assert_eq!(assistant.status, "interrupted");
    assert!(assistant
        .content
        .contains("will not be retried against the sidecar"));
    let scope = store
        .get_agent_scope(&seeded.session_id, &format!("s{}", seeded.assistant_seq))
        .expect("scope")
        .expect("row");
    assert_eq!(scope.status, "sealed");
    let _ = std::fs::remove_dir_all(dir);
}
