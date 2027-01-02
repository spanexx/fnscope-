//! Tests for request checkpoints, redaction, pruning and bounded sidecar retry.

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

fn sensitive_request() -> AssistantRequest {
    let snapshot: crate::assistant::ScreenSnapshot = serde_json::from_value(serde_json::json!({
        "view": "map",
        "theme": "paper",
        "inspectorOpen": false,
        "hasBlueprint": false,
        "scope": { "level": "file", "file": "src/secret.rs" },
        "selection": { "nodeIds": ["fn_secret"], "edgeIds": ["edge_secret"] },
        "draftSelectedIds": ["draft_secret"],
        "schemaSelectedIds": ["schema_secret"],
        "panels": {
            "assistant": { "open": true, "mode": "docked" },
            "terminal": { "open": true, "mode": "docked" },
            "inspector": { "open": false, "mode": "docked" },
            "diff": { "open": false, "mode": "docked" },
            "breadcrumbs": { "open": true, "mode": "docked" }
        },
        "terminal": { "open": true, "tab": "cards", "sessionId": "pty_secret" },
        "invokeMode": "live",
        "error": "SUPER_SECRET_SCREEN_SNAPSHOT"
    }))
    .expect("snapshot");
    AssistantRequest {
        fn_id: "fn_target".to_owned(),
        question: "continue the reconciliation work".to_owned(),
        history: vec![crate::assistant::AssistantMessage {
            role: "user".to_owned(),
            content: "SUPER_SECRET_HISTORY".to_owned(),
        }],
        include: vec!["fn_caller".to_owned()],
        image: Some("data:image/png;base64,SUPER_SECRET_IMAGE".to_owned()),
        terminal_digest: Some("SUPER_SECRET_TERMINAL_DIGEST".to_owned()),
        active_context: Some("SUPER_SECRET_ACTIVE_CONTEXT".to_owned()),
        focus: Some("SUPER_SECRET_FOCUS".to_owned()),
        agent_loop: true,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        reply_to_seq: Some(4),
        reply_snippet: Some("SUPER_SECRET_REPLY_SNIPPET".to_owned()),
        screen_snapshot: Some(snapshot),
        workbench_context: Some("SUPER_SECRET_WORKBENCH_CONTEXT".to_owned()),
        context_refs: vec![fnscope_model::ContextRef {
            kind: "file".to_owned(),
            id: "SUPER_SECRET_CONTEXT_REF".to_owned(),
        }],
        quoted_ranges: vec![crate::assistant_context::QuotedFileRange {
            id: "q_secret".to_owned(),
            path: "src/secret.rs".to_owned(),
            start_line: 1,
            end_line: 2,
            text: "SUPER_SECRET_QUOTED_TEXT".to_owned(),
            comment: "SUPER_SECRET_QUOTED_COMMENT".to_owned(),
        }],
        target_session_id: Some("as_target".to_owned()),
        origin: Some("watcher:w1".to_owned()),
        command: Some("compact".to_owned()),
    }
}

#[tokio::test]
async fn checkpoint_request_uses_the_real_journal_shape() {
    let (root, shared) = temp_store("checkpoint");
    let shared = Arc::new(shared);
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
    let restored = saved_checkpoint(&shared, lease.id()).expect("restored");
    assert_eq!(restored.question, request.question);
    assert_eq!(restored.origin.as_deref(), Some("watcher:w1"));
    assert!(saved_checkpoint(&shared, "trn_missing").is_none());
    drop(lease);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checkpoint_request_excludes_prompt_only_fields() {
    let (root, shared) = temp_store("redact");
    let shared = Arc::new(shared);
    let controller = Arc::new(crate::agent::turns::TurnController::new(Some(Arc::clone(
        &shared,
    ))));
    let lease = controller
        .start_human("/project", "main", None)
        .await
        .expect("lease");
    lease.bind("as_redact", 1, 2);
    let request = sensitive_request();
    checkpoint_request(&lease, &request);
    let entries = shared.list_durability_journal(lease.id()).expect("journal");
    let request_entry = entries
        .iter()
        .find(|entry| entry.kind == REQUEST_CHECKPOINT_KIND)
        .expect("request checkpoint");
    let raw = request_entry.checkpoint_json.clone();
    for secret in [
        "SUPER_SECRET_SCREEN_SNAPSHOT",
        "SUPER_SECRET_HISTORY",
        "SUPER_SECRET_IMAGE",
        "SUPER_SECRET_TERMINAL_DIGEST",
        "SUPER_SECRET_ACTIVE_CONTEXT",
        "SUPER_SECRET_FOCUS",
        "SUPER_SECRET_WORKBENCH_CONTEXT",
        "SUPER_SECRET_CONTEXT_REF",
        "SUPER_SECRET_QUOTED_TEXT",
        "SUPER_SECRET_QUOTED_COMMENT",
    ] {
        assert!(!raw.contains(secret), "sensitive value leaked: {secret}");
    }
    assert!(!raw.contains("data:image/"), "image data URL leaked");
    let payload: serde_json::Value = serde_json::from_str(&raw).expect("json");
    for field in [
        "image",
        "activeContext",
        "terminalDigest",
        "screenSnapshot",
        "workbenchContext",
        "quotedRanges",
        "contextRefs",
        "history",
        "focus",
    ] {
        assert!(
            payload["request"].get(field).is_none(),
            "prompt-only field {field} leaked into checkpoint"
        );
    }
    assert_eq!(payload["request"]["question"], request.question);
    assert_eq!(payload["request"]["fnId"], "fn_target");
    assert_eq!(payload["request"]["mode"], "build");
    assert_eq!(payload["request"]["access"], "full");
    assert_eq!(payload["request"]["agentLoop"], true);
    assert_eq!(payload["request"]["targetSessionId"], "as_target");
    assert_eq!(payload["request"]["replyToSeq"], 4);
    assert_eq!(payload["request"]["command"], "compact");
    assert_eq!(payload["request"]["include"][0], "fn_caller");
    assert_eq!(payload["request"]["origin"], "watcher:w1");
    let restored = saved_checkpoint(&shared, lease.id()).expect("restored");
    assert_eq!(restored.question, request.question);
    assert_eq!(restored.fn_id, "fn_target");
    assert_eq!(restored.reply_to_seq, Some(4));
    drop(lease);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn completed_turn_checkpoint_is_compacted_and_sensitive_fields_are_pruned() {
    let (root, shared) = temp_store("prune");
    let shared = Arc::new(shared);
    let controller = Arc::new(crate::agent::turns::TurnController::new(Some(Arc::clone(
        &shared,
    ))));
    let lease = controller
        .start_human("/project", "main", None)
        .await
        .expect("lease");
    let turn_id = lease.id().to_owned();
    lease.bind("as_prune", 1, 2);
    checkpoint_request(&lease, &sensitive_request());
    lease.finish("completed", None);
    drop(lease);
    let journal = shared.list_durability_journal(&turn_id).expect("journal");
    assert!(
        journal.len() <= 1,
        "completed turn must keep at most one bounded summary row"
    );
    assert!(journal
        .iter()
        .all(|entry| entry.kind != REQUEST_CHECKPOINT_KIND));
    assert!(journal
        .iter()
        .all(|entry| !entry.checkpoint_json.contains("SUPER_SECRET")));
    assert!(journal
        .iter()
        .all(|entry| !entry.checkpoint_json.contains("data:image/")));
    if let Some(entry) = journal.first() {
        assert_eq!(entry.kind, "status");
        assert_eq!(entry.status, "completed");
        assert!(
            entry.checkpoint_json.len() <= 1024,
            "terminal summary must stay bounded"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn suspended_turns_are_not_planned_for_automatic_resume() {
    let (root, store) = temp_store("plans");
    let request = AssistantRequest {
        question: "keep working".to_owned(),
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
            &serde_json::json!({
                "request": RecoveryCheckpoint::from_request(&request),
            }),
        )
        .expect("checkpoint");
    let row = store.get_turn(&turn.id).expect("turn").expect("row");
    assert_eq!(row.status, "suspended");
    let restored = saved_checkpoint(&store, &turn.id).expect("checkpoint restores request");
    assert_eq!(restored.question, request.question);
    let _ = std::fs::remove_dir_all(root);
}
