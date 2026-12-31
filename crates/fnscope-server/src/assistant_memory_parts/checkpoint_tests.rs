use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};

use super::*;

fn stored(seq: i64, role: &str, content: &str) -> StoredMessage {
    StoredMessage {
        id: format!("am_{seq}"),
        session_id: "as_test".to_owned(),
        seq,
        role: role.to_owned(),
        content: content.to_owned(),
        status: "complete".to_owned(),
        actions_json: None,
        source_msg_id: None,
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        reply_to_seq: None,
        reply_snippet: None,
        model: None,
        usage_json: None,
        duration_ms: None,
        origin: None,
    }
}

fn session() -> AssistantSession {
    AssistantSession {
        id: "as_test".to_owned(),
        scope_id: "/projects/demo".to_owned(),
        owner_key: fnscope_store::MAIN_SESSION_OWNER.to_owned(),
        culture_notes: String::new(),
        compaction_mode: "deterministic".to_owned(),
        token_ceiling: 50_000,
        focus_seq: 0,
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    }
}

#[test]
fn checkpoint_is_injected_in_system_and_hides_covered_hot_messages() {
    let session = session();
    let messages = [
        stored(1, "user", "old request"),
        stored(2, "assistant", "old answer"),
        stored(3, "user", "kept user turn"),
        stored(4, "assistant", "kept answer"),
        stored(5, "user", "current question"),
    ];
    let checkpoint = Checkpoint {
        through_seq: 2,
        summary: "## Objective\n- Ship compaction\n## Next Move\n1. Test it".to_owned(),
    };
    let recall = [stored(1, "user", "explicitly recalled old request")];
    let layers = build_layers_with_checkpoint(
        &session,
        &messages,
        "",
        &recall,
        "Scope: Demo",
        &[],
        None,
        "What next?",
        5,
        50_000,
        Some(&checkpoint),
    );
    assert!(layers.system.contains("Conversation checkpoint:"));
    assert!(layers.system.contains("## Objective\n- Ship compaction"));
    assert!(layers.prompt.contains("Question: What next?"));
    assert!(layers.prompt.contains("Scope: Demo"));
    let contents: Vec<&str> = layers
        .history
        .iter()
        .map(|message| message.content.as_str())
        .collect();
    assert!(contents.contains(&"kept user turn"));
    assert!(contents.contains(&"kept answer"));
    assert!(!contents.iter().any(|text| *text == "old request"));
    assert!(!contents.iter().any(|text| *text == "old answer"));
    assert!(contents
        .iter()
        .any(|text| text.contains("[m1] user: explicitly recalled old request")));
    assert_eq!(layers.stats.hot_window_start, 2);
}

#[test]
fn checkpoint_summary_is_bounded_in_the_system_prefix() {
    let session = session();
    let messages = [
        stored(1, "user", "old"),
        stored(2, "assistant", "old"),
        stored(3, "user", "current"),
    ];
    let checkpoint = Checkpoint {
        through_seq: 2,
        summary: "x".repeat(100_000),
    };
    let layers = build_layers_with_checkpoint(
        &session,
        &messages,
        "",
        &[],
        "",
        &[],
        None,
        "question",
        3,
        50_000,
        Some(&checkpoint),
    );
    assert!(layers.system.contains("Conversation checkpoint:"));
    assert!(!layers.system.contains(&"x".repeat(20_000)));
    assert!(
        estimate_tokens(&layers.system)
            <= STATIC_TOKEN_CAP + CULTURE_TOKEN_CAP + CHECKPOINT_TOKEN_CAP
    );
    assert!(layers.stats.total_tokens <= 50_000);
}

#[test]
fn without_a_checkpoint_the_original_builder_is_unchanged() {
    let session = session();
    let messages = [
        stored(1, "user", "first"),
        stored(2, "assistant", "second"),
        stored(3, "user", "current"),
    ];
    let base = build_layers(
        &session,
        &messages,
        "",
        &[],
        "anchor",
        &[],
        None,
        "q",
        3,
        50_000,
    );
    let with_none = build_layers_with_checkpoint(
        &session,
        &messages,
        "",
        &[],
        "anchor",
        &[],
        None,
        "q",
        3,
        50_000,
        None,
    );
    assert_eq!(base, with_none);
    assert!(!base.system.contains("Conversation checkpoint"));
}
