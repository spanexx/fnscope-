use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = env::temp_dir().join(format!(
        "fnscope-opencode-err-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&root).expect("temp dir");
    let store = Store::open(root.join("fnscope.db")).expect("store");
    (root, store)
}

struct Fixture {
    root: PathBuf,
    store: Arc<Store>,
    session_id: String,
    emitter: Emitter,
    state: TurnState,
    input: OpencodeTurnInput,
}

fn fixture(label: &str) -> Fixture {
    let (root, store) = temp_store(label);
    let store = Arc::new(store);
    let session = store
        .get_or_create_assistant_session(&root.to_string_lossy())
        .expect("session");
    store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("assistant placeholder");
    store
        .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
        .expect("scope");
    let emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
    let config = crate::workspace::WorkspaceConfig {
        scopes: vec![crate::workspace::ScopeConfig {
            id: "s1".to_owned(),
            label: "OpenCode error test".to_owned(),
            note: String::new(),
            scan_root: root.clone(),
            display_root: ".".to_owned(),
            manifest_path: root.join("fnscope.json"),
            project_root: None,
            default_function_id: None,
            invoke_mode: None,
        }],
        default_scope: "s1".to_owned(),
        bind: "127.0.0.1:0".parse().expect("addr"),
        invoke_mode: crate::InvokeMode::Simulate,
        watch: false,
        db_path: None,
    };
    let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
    let rescan = crate::rescan::RescanCoordinator::new(Some(Arc::clone(&store)), registry);
    let input = OpencodeTurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: 1,
        project_scope_id: "project-1".to_owned(),
        mcp_base_url: "http://127.0.0.1:1".to_owned(),
        root: root.clone(),
        mode: "build".to_owned(),
        access: "full".to_owned(),
        question: String::new(),
        context: String::new(),
        provider: None,
        thinking: None,
        watcher_id: None,
        allowed_tools: Vec::new(),
        read_only: false,
        cancel: CancelToken::new(),
        rescan,
        retry_on_transport_failure: false,
    };
    Fixture {
        root,
        store,
        session_id: session.id,
        emitter,
        state: TurnState::new(HashSet::new()),
        input,
    }
}

fn run_session_error(fixture: &mut Fixture, event: &Value) {
    let client = OpenCodeClient::new("http://127.0.0.1:1".to_owned());
    let mut handled = HashSet::new();
    let mut saw_busy = false;
    let mut idle_seen = false;
    handle_sse_event(
        event,
        "ses_test",
        &client,
        &fixture.input,
        "s1",
        Instant::now() + Duration::from_secs(5),
        &mut fixture.state,
        &mut fixture.emitter,
        &mut handled,
        &mut saw_busy,
        &mut idle_seen,
        None,
    );
}

#[test]
fn quota_session_error_flows_to_error_action_failed_and_ok_false_response() {
    let mut fixture = fixture("quota");
    let event = json!({
        "type": "session.error",
        "properties": {
            "sessionID": "ses_test",
            "error": {
                "name": "APIError",
                "data": {
                    "message": "You exceeded your current quota, please check your plan.",
                    "statusCode": 429,
                    "isRetryable": false
                }
            }
        }
    });
    run_session_error(&mut fixture, &event);
    let message = fixture.state.error.clone().expect("turn error recorded");
    assert!(message.contains("Quota or rate limit error"), "{message}");
    assert!(message.contains("exceeded your current quota"), "{message}");

    let (reason, answer, error) = finalize_turn_outcome("session_idle", "", || {
        let answer = fixture.state.finish(&mut fixture.emitter);
        (answer, fixture.state.error.clone())
    });
    assert_eq!(reason, "error");
    assert!(answer.contains("exceeded your current quota"), "{answer}");
    assert!(error.is_some());

    emit_engine_failure(&mut fixture.emitter, answer.trim());
    fixture
        .store
        .update_assistant_message(&fixture.session_id, 1, "failed", Some(&answer), None)
        .expect("persist failed message");
    let events = fixture
        .store
        .list_agent_events(&fixture.session_id, "s1", 0)
        .expect("events");
    let failed = events
        .iter()
        .find(|event| event.kind == "ActionFailed")
        .expect("ActionFailed persisted");
    assert_eq!(failed.call_id.as_deref(), Some("engine"));
    let payload: Value = serde_json::from_str(&failed.payload_json).expect("payload");
    assert_eq!(payload["retryable"], false);
    assert!(payload["error"]
        .as_str()
        .is_some_and(|text| text.contains("exceeded your current quota")));
    assert!(!events.iter().any(|event| event.kind == "FinalReply"));

    let messages = fixture
        .store
        .list_assistant_messages(&fixture.session_id, 10)
        .expect("messages");
    assert_eq!(messages[0].status, "failed");
    assert!(messages[0].content.contains("exceeded your current quota"));

    let result = AgentTurnResult {
        scope_id: "s1".to_owned(),
        answer,
        status: "failed".to_owned(),
        reason: "error",
        wrote: false,
        model: None,
        usage: None,
        duration_ms: 10,
    };
    let outcome = crate::assistant_outcomes::engine_outcome(&result);
    assert!(!outcome.ok);
    assert_eq!(outcome.reason.as_deref(), Some("error"));
    assert!(outcome
        .error
        .as_deref()
        .is_some_and(|text| text.contains("exceeded your current quota")));
    let _ = fs::remove_dir_all(fixture.root);
}

#[test]
fn message_info_error_sets_turn_error_on_snapshot_and_sse() {
    let mut first = fixture("info-error");
    let message = json!({
        "info": {
            "id": "msg_a",
            "role": "assistant",
            "sessionID": "ses_test",
            "error": {
                "name": "APIError",
                "data": { "message": "Invalid API key", "statusCode": 401 }
            }
        },
        "parts": []
    });
    first.state.observe_messages(&[message], &mut first.emitter);
    let message = first.state.error.clone().expect("error");
    assert!(message.contains("Authentication error"), "{message}");
    assert!(message.contains("Invalid API key"), "{message}");

    let mut second = fixture("info-error-sse");
    let event = json!({
        "type": "message.updated",
        "properties": {
            "sessionID": "ses_test",
            "info": {
                "id": "msg_b",
                "role": "assistant",
                "sessionID": "ses_test",
                "error": { "name": "APIError", "data": { "message": "Rate limit exceeded", "statusCode": 429 } }
            }
        }
    });
    second
        .state
        .observe_event("ses_test", &event, &mut second.emitter);
    assert!(second
        .state
        .error
        .as_deref()
        .is_some_and(|text| text.contains("Rate limit exceeded")));
    let _ = fs::remove_dir_all(first.root);
    let _ = fs::remove_dir_all(second.root);
}

#[test]
fn step_finish_error_reason_marks_turn_error_and_counts_as_terminal() {
    let mut fixture = fixture("step-error");
    let message = json!({
        "info": { "id": "msg_a", "role": "assistant", "sessionID": "ses_test" },
        "parts": [json!({ "id": "p_finish", "type": "step-finish", "reason": "error" })]
    });
    fixture
        .state
        .observe_messages(&[message], &mut fixture.emitter);
    assert!(fixture
        .state
        .error
        .as_deref()
        .is_some_and(|text| text.contains("ended the step with an error")));
    assert!(fixture.state.looks_complete());
    let (reason, answer, _) = finalize_turn_outcome("session_idle", "", || {
        let answer = fixture.state.finish(&mut fixture.emitter);
        (answer, fixture.state.error.clone())
    });
    assert_eq!(reason, "error");
    assert!(answer.contains("ended the step with an error"), "{answer}");
    let _ = fs::remove_dir_all(fixture.root);
}

#[test]
fn empty_idle_turn_is_error_and_normal_answer_stays_final() {
    let mut empty = fixture("empty-idle");
    let (reason, answer, error) = finalize_turn_outcome("session_idle", "", || {
        let answer = empty.state.finish(&mut empty.emitter);
        (answer, empty.state.error.clone())
    });
    assert_eq!(reason, "error");
    assert!(answer.contains("without producing an answer"), "{answer}");
    assert_eq!(error.as_deref(), Some(answer.as_str()));
    let _ = fs::remove_dir_all(empty.root);

    let mut normal = fixture("normal");
    let message = json!({
        "info": { "id": "msg_a", "role": "assistant", "sessionID": "ses_test" },
        "parts": [
            json!({ "id": "p_text", "type": "text", "text": "Done." }),
            json!({ "id": "p_finish", "type": "step-finish", "reason": "stop" })
        ]
    });
    normal
        .state
        .observe_messages(&[message], &mut normal.emitter);
    let (reason, answer, error) = finalize_turn_outcome("session_idle", "", || {
        let answer = normal.state.finish(&mut normal.emitter);
        (answer, normal.state.error.clone())
    });
    assert_eq!(reason, "final");
    assert_eq!(answer, "Done.");
    assert!(error.is_none());
    let events = normal
        .store
        .list_agent_events(&normal.session_id, "s1", 0)
        .expect("events");
    assert!(events.iter().any(|event| event.kind == "FinalReply"));
    assert!(!events.iter().any(|event| event.kind == "ActionFailed"));
    let result = AgentTurnResult {
        scope_id: "s1".to_owned(),
        answer,
        status: "complete".to_owned(),
        reason: "final",
        wrote: false,
        model: None,
        usage: None,
        duration_ms: 10,
    };
    let outcome = crate::assistant_outcomes::engine_outcome(&result);
    assert!(outcome.ok);
    assert!(outcome.error.is_none());
    assert!(outcome.reason.is_none());
    let _ = fs::remove_dir_all(normal.root);
}

#[test]
fn cancelled_turn_stays_cancelled_without_error_action() {
    let mut finalized = false;
    let (reason, answer, error) = finalize_turn_outcome("cancelled", "Partial.", || {
        finalized = true;
        (String::new(), Some("ignored".to_owned()))
    });
    assert_eq!(reason, "cancelled");
    assert_eq!(answer, "Partial.");
    assert!(error.is_none());
    assert!(!finalized);
}
