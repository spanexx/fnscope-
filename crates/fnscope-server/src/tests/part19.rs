use super::*;

#[tokio::test]
async fn steering_pending_input_cancels_active_human_turn_and_runs_next_with_partial_output() {
    let entered = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let calls = Arc::new(std::sync::Mutex::new(0usize));
    let backend = Arc::new(GatedAssistant {
        calls: Arc::clone(&calls),
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    });
    let (state, _root, dir) = assistant_store_state(Some(backend));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");

    let first_app = app.clone();
    let first_scope = scope_id.clone();
    let first = tokio::spawn(async move {
        call(
            first_app,
            assistant_loop_request(
                &format!("/api/scopes/{first_scope}/assistant"),
                "Initial long work",
                None,
            ),
        )
        .await
    });
    for _ in 0..200 {
        let started = *entered.0.lock().expect("entered flag");
        if started
            && state
                .turns
                .status(&project_key, "main")
                .active_turn
                .is_some()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        *entered.0.lock().expect("entered flag"),
        "first turn blocked in model"
    );

    let response = call(
        app.clone(),
        assistant_loop_request(
            &format!("/api/scopes/{scope_id}/assistant/inbox"),
            "Change direction now",
            Some("steer"),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(120)).await;
    {
        let (flag, ready) = &*release;
        *flag.lock().expect("release flag") = true;
        ready.notify_all();
    }
    let _ = tokio::time::timeout(Duration::from_secs(5), first)
        .await
        .expect("first turn finishes")
        .expect("first join");
    let session = store
        .get_or_create_assistant_session(&project_key)
        .expect("session");
    let mut messages = Vec::new();
    for _ in 0..300 {
        messages = store
            .list_assistant_messages(&session.id, 20)
            .expect("messages");
        if messages.len() == 4
            && messages[1].status == "interrupted"
            && messages[3].status == "complete"
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 4, "steer delivered as the next turn");
    assert_eq!(messages[0].content, "Initial long work");
    assert_eq!(messages[1].status, "interrupted");
    assert_eq!(messages[1].content, "Initial partial output.");
    assert_eq!(messages[2].content, "Change direction now");
    assert_eq!(messages[3].status, "complete");
    assert_eq!(messages[3].content, "Steered answer.");
    assert_eq!(*calls.lock().expect("calls"), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn pending_inbox_resumes_on_router_build() {
    let (assistant, _replies, calls) =
        ScriptedAssistant::new(vec![Ok("Resumed answer.".to_owned())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let project_key = session_scope_key(&scope);
    let store = state.registry.store().expect("store");
    let session = store
        .get_or_create_assistant_session(&project_key)
        .expect("session");
    let request = assistant::AssistantRequest {
        fn_id: "target".to_owned(),
        question: "Resume me".to_owned(),
        include: Vec::new(),
        agent_loop: true,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        ..Default::default()
    };
    store
        .admit_session_inbox(
            &session.id,
            &project_key,
            "main",
            "queue",
            "Resume me",
            &serde_json::to_string(&request).expect("request json"),
        )
        .expect("seed pending");
    let _app = build_router(Arc::clone(&state));
    let mut messages = Vec::new();
    for _ in 0..300 {
        messages = store
            .list_assistant_messages(&session.id, 20)
            .expect("messages");
        if messages.len() == 2 && messages[1].status == "complete" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].content, "Resume me");
    assert_eq!(messages[1].content, "Resumed answer.");
    assert_eq!(calls.lock().expect("calls").len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
