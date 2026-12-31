//! Tests for restart continuation and bounded sidecar retry.

use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (std::path::PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "fnscope-recovery-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("temp");
    let store = Store::open(root.join("fnscope.db")).expect("store");
    (root, store)
}

#[tokio::test]
async fn checkpoint_request_uses_the_real_journal_shape() {
    let (root, store) = temp_store("checkpoint");
    let shared = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let controller = Arc::new(crate::agent::turns::TurnController::new(Some(Arc::clone(
        &shared,
    ))));
    let lease = controller
        .start_human("/project", "main", None)
        .await
        .expect("lease");
    lease.bind("as_test", 4, 5);
    let request = AssistantRequest {
        question: "continue the reconciliation work".to_owned(),
        agent_loop: true,
        origin: Some("watcher:w1".to_owned()),
        ..AssistantRequest::default()
    };
    checkpoint_request(&lease, &request);
    let entries = shared.list_durability_journal(lease.id()).expect("journal");
    let request_entry = entries
        .iter()
        .find(|entry| entry.kind == REQUEST_CHECKPOINT_KIND)
        .expect("request checkpoint");
    assert_eq!(request_entry.status, "running");
    let payload: serde_json::Value =
        serde_json::from_str(&request_entry.checkpoint_json).expect("json");
    assert_eq!(payload["request"]["question"], request.question);
    assert_eq!(payload["origin"], "watcher:w1");
    let restored = saved_request(&shared, lease.id()).expect("restored");
    assert_eq!(restored.question, request.question);
    assert_eq!(restored.origin.as_deref(), Some("watcher:w1"));
    assert!(saved_request(&shared, "trn_missing").is_none());
    drop(lease);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn plan_resumes_skips_interrupted_and_dedupes_conversations() {
    let (root, store) = temp_store("plans");
    let request = AssistantRequest {
        question: "keep working".to_owned(),
        agent_loop: true,
        ..AssistantRequest::default()
    };
    let payload = serde_json::json!({
        "request": serde_json::to_value(&request).expect("value")
    });
    let seed = |status: &str, origin: Option<&str>, resume_entries: usize| {
        let session = store
            .get_or_create_assistant_session("/project")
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
        let assistant = store
            .append_assistant_message(
                &session.id,
                "assistant",
                "",
                "interrupted",
                None,
                Some(&user.id),
            )
            .expect("assistant");
        let turn = store
            .create_turn("/project", "main", origin, "human", status)
            .expect("turn");
        store
            .bind_turn(
                &turn.id,
                &session.id,
                user.seq,
                assistant.seq,
                &format!("s{}", assistant.seq),
            )
            .expect("bind");
        store
            .append_durability_journal(
                "/project",
                Some(&session.id),
                &turn.id,
                REQUEST_CHECKPOINT_KIND,
                "running",
                &payload,
            )
            .expect("checkpoint");
        for attempt in 0..resume_entries {
            store
                .append_durability_journal(
                    "/project",
                    Some(&session.id),
                    &turn.id,
                    RESUME_JOURNAL_KIND,
                    "running",
                    &serde_json::json!({ "attempt": attempt + 1 }),
                )
                .expect("resume");
        }
        (session, user, assistant, turn)
    };
    let (_, _, _, older) = seed("suspended", None, 0);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let (_, _, _, newest) = seed("suspended", Some("watcher:w1"), 1);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let (_, _, _, stopped) = seed("interrupted", None, 0);
    let scopes = vec![("project-scope".to_owned(), "/project".to_owned())];
    let plans = plan_resumes(&store, &scopes);
    assert_eq!(plans.len(), 1, "one resume per conversation, newest first");
    let plan = &plans[0];
    assert_eq!(plan.turn.id, newest.id);
    assert_ne!(plan.turn.id, stopped.id);
    assert_ne!(plan.turn.id, older.id);
    assert_eq!(plan.request.origin.as_deref(), Some("watcher:w1"));
    assert_eq!(plan.target.origin.as_deref(), Some("watcher:w1"));
    assert!(plan.target.user_seq > 0);
    assert!(plan.target.assistant_seq > plan.target.user_seq);
    assert_eq!(plan.attempts_used, 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn exhausted_turns_terminalize_without_another_resume() {
    let (root, store) = temp_store("exhausted");
    let request = AssistantRequest {
        question: "try again".to_owned(),
        agent_loop: true,
        ..AssistantRequest::default()
    };
    let session = store
        .get_or_create_assistant_session("/project")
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
    let assistant = store
        .append_assistant_message(
            &session.id,
            "assistant",
            "",
            "interrupted",
            None,
            Some(&user.id),
        )
        .expect("assistant");
    store
        .open_agent_scope(
            &format!("s{}", assistant.seq),
            &session.id,
            assistant.seq,
            None,
            "build",
            "Execution Scope",
        )
        .expect("scope");
    let turn = store
        .create_turn("/project", "main", None, "human", "suspended")
        .expect("turn");
    store
        .bind_turn(
            &turn.id,
            &session.id,
            user.seq,
            assistant.seq,
            &format!("s{}", assistant.seq),
        )
        .expect("bind");
    store
        .append_durability_journal(
            "/project",
            Some(&session.id),
            &turn.id,
            REQUEST_CHECKPOINT_KIND,
            "running",
            &serde_json::json!({ "request": serde_json::to_value(&request).expect("value") }),
        )
        .expect("checkpoint");
    for _ in 0..MAX_AUTO_RESUME_ATTEMPTS {
        store
            .append_durability_journal(
                "/project",
                Some(&session.id),
                &turn.id,
                RESUME_JOURNAL_KIND,
                "running",
                &serde_json::json!({ "attempt": 1 }),
            )
            .expect("resume");
    }
    let scopes = vec![("project-scope".to_owned(), "/project".to_owned())];
    let plans = plan_resumes(&store, &scopes);
    assert!(plans.is_empty());
    let row = store.get_turn(&turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "failed");
    let message = store
        .get_assistant_message(&session.id, assistant.seq)
        .expect("message")
        .expect("row");
    assert_eq!(message.status, "interrupted");
    assert!(message.content.contains("will not be resumed"));
    let scope = store
        .get_agent_scope(&session.id, &format!("s{}", assistant.seq))
        .expect("scope")
        .expect("row");
    assert_eq!(scope.status, "sealed");
    let _ = std::fs::remove_dir_all(root);
}
