use super::*;
use fnscope_store::{AssistantCompaction, AssistantMessage};

fn msg(seq: i64, role: &str, content: &str) -> AssistantMessage {
    AssistantMessage {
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

fn completed(through_seq: i64, summary: &str) -> AssistantCompaction {
    AssistantCompaction {
        id: "ac_1".to_owned(),
        assistant_session_id: "as_test".to_owned(),
        project_scope_id: "/projects/demo".to_owned(),
        owner_key: "main".to_owned(),
        through_seq,
        reason: "auto".to_owned(),
        status: "completed".to_owned(),
        summary: summary.to_owned(),
        ..AssistantCompaction::default()
    }
}

#[test]
fn cutoff_keeps_newest_messages_within_keep_budget() {
    let messages = vec![
        msg(1, "user", &"a".repeat(400)),
        msg(2, "assistant", &"b".repeat(400)),
        msg(3, "user", &"c".repeat(400)),
        msg(4, "assistant", &"d".repeat(400)),
        msg(5, "user", "current"),
    ];
    let plan = plan_cutoff(&messages, 0, 5, 120, None).expect("plan");
    // Two messages of ~100 tokens fit in 120, oldest two compacted.
    assert_eq!(plan.through_seq, 2);
    assert_eq!(
        plan.compacted.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(
        plan.kept.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![3, 4]
    );
    assert!(plan.tokens_kept <= 120);
    assert!(plan.tokens_compacted > 0);
}

#[test]
fn cutoff_forces_at_least_one_message_and_respects_previous_checkpoint() {
    let messages = vec![
        msg(1, "user", "small one"),
        msg(2, "assistant", "small two"),
        msg(3, "user", "current"),
    ];
    let plan = plan_cutoff(&messages, 0, 3, 15_000, None).expect("plan");
    assert_eq!(plan.through_seq, 1);
    assert_eq!(plan.kept.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![2]);

    let prev = completed(2, "## Objective\n- keep me");
    let messages = vec![
        msg(1, "user", "old"),
        msg(2, "assistant", "old"),
        msg(3, "user", "newer"),
        msg(4, "assistant", "newer reply"),
        msg(5, "user", "current"),
    ];
    let plan = plan_cutoff(&messages, 0, 5, 15_000, Some(&prev)).expect("plan");
    assert_eq!(plan.through_seq, 3);
    assert_eq!(
        plan.compacted.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![3]
    );

    let no_new = vec![
        msg(1, "user", "old"),
        msg(2, "assistant", "old"),
        msg(3, "user", "current"),
    ];
    let plan = plan_cutoff(&no_new, 0, 3, 15_000, Some(&prev)).expect("plan");
    assert_eq!(plan.through_seq, 2);
    assert!(plan.compacted.is_empty());
}

#[test]
fn prompt_template_contains_required_sections_and_rules() {
    let messages = vec![msg(1, "user", "Fix `src/lib.rs` now")];
    let (system, prompt) = build_summary_prompt(None, &messages.iter().collect::<Vec<_>>());
    assert!(system.contains("checkpoint"));
    for heading in [
        "## Objective",
        "## Requirements",
        "## Decisions",
        "## Work State",
        "### Completed",
        "### Active",
        "### Blocked",
        "## Next Move",
        "## Relevant Files",
        "## Important Context",
    ] {
        assert!(prompt.contains(heading), "{heading}");
    }
    assert!(prompt.contains("[User #m1]: Fix `src/lib.rs` now"));
    let (_, update) = build_summary_prompt(Some("## Objective\n- old"), &[]);
    assert!(update.contains("Existing checkpoint"));
}

#[test]
fn deterministic_fallback_is_markdown_and_preserves_previous_when_unchanged() {
    let messages = vec![
        msg(1, "user", "Always test `src/app.ts`."),
        msg(2, "assistant", "I will."),
    ];
    let refs = messages.iter().collect::<Vec<_>>();
    let summary = deterministic_summary(None, &refs, 2);
    assert!(summary.contains("## Objective"));
    assert!(summary.contains("## Work State"));
    assert!(summary.contains("### Blocked"));
    assert!(summary.contains("`src/app.ts`"));
    assert!(summary.chars().count() <= MAX_SUMMARY_CHARS);
    assert_eq!(
        deterministic_summary(Some("old summary"), &[], 2),
        "old summary"
    );
}
