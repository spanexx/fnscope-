use super::*;

#[test]
fn assistant_list_is_oldest_first_and_honours_the_limit() {
    let dir = TestDir::new("assistant-list");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/list")
        .expect("session");
    for (index, role) in ["user", "assistant", "user", "assistant"]
        .iter()
        .enumerate()
    {
        store
            .append_assistant_message(
                &session.id,
                role,
                &format!("turn {index}"),
                "complete",
                None,
                None,
            )
            .expect("append");
    }

    let all = store
        .list_assistant_messages(&session.id, 10)
        .expect("list all");
    assert_eq!(
        all.iter().map(|message| message.seq).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    let first_two = store
        .list_assistant_messages(&session.id, 2)
        .expect("list two");
    assert_eq!(
        first_two
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>(),
        vec!["turn 0", "turn 1"]
    );
}

#[test]
fn assistant_recall_by_ids_and_radius_is_chronological_and_clamps_the_radius() {
    let dir = TestDir::new("assistant-recall-ids");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/recall")
        .expect("session");
    for seq in 1..=12 {
        let role = if seq % 2 == 0 { "assistant" } else { "user" };
        store
            .append_assistant_message(
                &session.id,
                role,
                &format!("turn {seq}"),
                "complete",
                None,
                None,
            )
            .expect("append");
    }

    assert_eq!(parse_message_ref("m14"), Some(14));
    assert_eq!(parse_message_ref("14"), None);
    assert_eq!(parse_message_ref("m0"), None);
    assert_eq!(parse_message_ref("m_x"), None);

    let around = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                ids: vec!["m5".to_owned()],
                radius: 1,
                ..RecallQuery::default()
            },
        )
        .expect("radius recall");
    assert_eq!(
        around.iter().map(|message| message.seq).collect::<Vec<_>>(),
        vec![4, 5, 6]
    );

    // 20 - 100 would reach seq 1; the clamp to 10 leaves the archive's tail.
    let clamped = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                ids: vec!["m20".to_owned()],
                radius: 100,
                ..RecallQuery::default()
            },
        )
        .expect("clamped recall");
    assert_eq!(
        clamped
            .iter()
            .map(|message| message.seq)
            .collect::<Vec<_>>(),
        vec![10, 11, 12]
    );

    let missing = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                ids: vec!["m99".to_owned(), "nope".to_owned()],
                ..RecallQuery::default()
            },
        )
        .expect("missing ids");
    assert!(missing.is_empty());
}

#[test]
fn assistant_recall_by_range_is_inclusive_and_ordered() {
    let dir = TestDir::new("assistant-recall-range");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/range")
        .expect("session");
    for seq in 1..=6 {
        store
            .append_assistant_message(
                &session.id,
                "user",
                &format!("turn {seq}"),
                "complete",
                None,
                None,
            )
            .expect("append");
    }

    let window = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                from: Some("m3".to_owned()),
                to: Some("m5".to_owned()),
                ..RecallQuery::default()
            },
        )
        .expect("range");
    assert_eq!(
        window.iter().map(|message| message.seq).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );

    let reversed = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                from: Some("m5".to_owned()),
                to: Some("m2".to_owned()),
                ..RecallQuery::default()
            },
        )
        .expect("reversed range");
    assert!(reversed.is_empty());
}

#[test]
fn assistant_recall_by_query_is_case_insensitive_and_honours_the_limit() {
    let dir = TestDir::new("assistant-recall-query");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/query")
        .expect("session");
    for seq in 1..=60 {
        let content = if seq == 7 || seq == 21 {
            format!("turn {seq}: DictationSession handles this")
        } else {
            format!("turn {seq}: unrelated")
        };
        store
            .append_assistant_message(&session.id, "user", &content, "complete", None, None)
            .expect("append");
    }

    let hits = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                query: Some("dictationsession".to_owned()),
                limit: Some(6),
                ..RecallQuery::default()
            },
        )
        .expect("query");
    assert_eq!(
        hits.iter().map(|message| message.seq).collect::<Vec<_>>(),
        vec![7, 21],
        "case-insensitive, oldest-first"
    );

    let capped = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                query: Some("unrelated".to_owned()),
                limit: Some(500),
                ..RecallQuery::default()
            },
        )
        .expect("capped query");
    assert_eq!(capped.len(), 50, "limit clamps to 50");
    assert_eq!(capped[0].seq, 1, "the earliest matches are kept");
}

#[test]
fn assistant_recall_includes_actions_only_when_asked_and_stays_under_the_cap() {
    let dir = TestDir::new("assistant-recall-actions");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/actions")
        .expect("session");
    store
        .append_assistant_message(
            &session.id,
            "assistant",
            "wrote the schema",
            "awaiting_confirmation",
            Some(r#"[{"verb":"blueprint","action":"deleteSchema","args":{}}]"#),
            None,
        )
        .expect("with actions");
    for _ in 0..40 {
        store
            .append_assistant_message(
                &session.id,
                "assistant",
                &"z".repeat(4_000),
                "complete",
                None,
                None,
            )
            .expect("bulk");
    }

    let bare = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                from: Some("m1".to_owned()),
                to: Some("m1".to_owned()),
                ..RecallQuery::default()
            },
        )
        .expect("bare");
    assert_eq!(bare.len(), 1);
    assert!(bare[0].actions_json.is_none());

    let with_actions = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                from: Some("m1".to_owned()),
                to: Some("m1".to_owned()),
                include_actions: true,
                ..RecallQuery::default()
            },
        )
        .expect("with actions");
    assert!(with_actions[0]
        .actions_json
        .as_deref()
        .is_some_and(|json| json.contains("deleteSchema")));

    let capped = store
        .recall_assistant_messages(
            &session.id,
            &RecallQuery {
                from: Some("m2".to_owned()),
                to: Some("m41".to_owned()),
                ..RecallQuery::default()
            },
        )
        .expect("capped");
    let tokens: usize = capped
        .iter()
        .map(|message| (message.content.chars().count() + 3) / 4)
        .sum();
    assert!(tokens <= RECALL_TOKEN_CAP);
    assert_eq!(capped.len(), 15, "1000-token rows stop at the 15K cap");
}

#[test]
fn assistant_reset_advances_focus_clears_culture_and_keeps_messages() {
    let dir = TestDir::new("assistant-reset");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/reset")
        .expect("session");
    store
        .append_assistant_message(&session.id, "user", "one", "complete", None, None)
        .expect("user");
    store
        .append_assistant_message(&session.id, "assistant", "two", "complete", None, None)
        .expect("assistant");
    store
        .lock()
        .execute(
            "UPDATE assistant_sessions SET culture_notes = '{\"directives\":[]}' WHERE id = ?1",
            [&session.id],
        )
        .expect("seed culture");

    let reset = store
        .reset_assistant_focus(&session.id)
        .expect("reset focus");
    assert_eq!(reset.focus_seq, 2);
    assert_eq!(reset.culture_notes, "");
    assert_eq!(
        store
            .list_assistant_messages(&session.id, 10)
            .expect("archive")
            .len(),
        2,
        "reset never deletes archived turns"
    );
    assert_eq!(
        store
            .get_or_create_assistant_session("/projects/reset")
            .expect("reload")
            .focus_seq,
        2
    );
}

#[test]
fn assistant_settings_update_and_validate_the_documented_values() {
    let dir = TestDir::new("assistant-settings");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/settings")
        .expect("session");

    store
        .set_assistant_settings(&session.id, 200_000, "llm")
        .expect("valid settings");
    let updated = store
        .get_or_create_assistant_session("/projects/settings")
        .expect("reload");
    assert_eq!(updated.token_ceiling, 200_000);
    assert_eq!(updated.compaction_mode, "llm");

    assert!(store
        .set_assistant_settings(&session.id, 12_345, "llm")
        .is_err());
    assert!(store
        .set_assistant_settings(&session.id, 50_000, "automatic")
        .is_err());
    let unchanged = store
        .get_or_create_assistant_session("/projects/settings")
        .expect("reload after reject");
    assert_eq!(unchanged.token_ceiling, 200_000);
    assert_eq!(unchanged.compaction_mode, "llm");
    assert!(store
        .set_assistant_settings("as_missing", 50_000, "deterministic")
        .is_err());
}

#[test]
fn assistant_session_defaults_apply_only_when_creating() {
    let dir = TestDir::new("assistant-defaults");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let created = store
        .get_or_create_assistant_session_with_defaults("/projects/defaults", 200_000, "llm")
        .expect("create with defaults");
    assert_eq!(created.token_ceiling, 200_000);
    assert_eq!(created.compaction_mode, "llm");

    let existing = store
        .get_or_create_assistant_session_with_defaults(
            "/projects/defaults",
            16_000,
            "deterministic",
        )
        .expect("existing row");
    assert_eq!(existing.id, created.id);
    assert_eq!(existing.token_ceiling, 200_000);
    assert_eq!(existing.compaction_mode, "llm");
    assert_eq!(
        store
            .get_or_create_assistant_session("/projects/defaults")
            .expect("legacy helper")
            .token_ceiling,
        200_000
    );
    assert!(store
        .get_or_create_assistant_session_with_defaults("/projects/bad", 12_345, "llm")
        .is_err());
    assert!(store
        .get_or_create_assistant_session_with_defaults("/projects/bad", 50_000, "magic")
        .is_err());
}
