use super::*;

#[test]
fn durability_journal_redacts_prompt_only_fields_and_bounds_terminal_summary() {
    let dir = TestDir::new("journal-redaction");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let turn = store
        .create_turn("/project", "main", None, "human", "running")
        .expect("turn");
    let raw = serde_json::json!({
        "request": {
            "question": "keep this question",
            "mode": "build",
            "image": "data:image/png;base64,SECRET_IMAGE",
            "activeContext": "SECRET_ACTIVE",
            "active_context": "SECRET_ACTIVE_SNAKE",
            "terminalDigest": "SECRET_TERMINAL",
            "screenSnapshot": { "error": "SECRET_SCREEN" },
            "workbenchContext": "SECRET_WORKBENCH",
            "quotedRanges": [{ "text": "SECRET_QUOTED" }],
            "contextRefs": [{ "id": "SECRET_REF" }],
            "history": [{ "role": "user", "content": "SECRET_HISTORY" }],
            "focus": "SECRET_FOCUS"
        },
        "dataUrl": "prefix data:image/png;base64,SECRET_INLINE"
    });
    store
        .append_durability_journal("/project", None, &turn.id, "request", "running", &raw)
        .expect("append request");
    let entries = store.list_durability_journal(&turn.id).expect("journal");
    assert_eq!(entries.len(), 1);
    let raw_entry = &entries[0].checkpoint_json;
    assert!(!raw_entry.contains("SECRET"));
    assert!(!raw_entry.contains("data:image/"));
    let payload: serde_json::Value = serde_json::from_str(raw_entry).expect("json");
    assert_eq!(payload["request"]["question"], "keep this question");
    assert_eq!(payload["request"]["mode"], "build");
    for field in [
        "image",
        "activeContext",
        "active_context",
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
            "{field} must be removed from durable checkpoints"
        );
    }
    assert_eq!(payload["dataUrl"], "[redacted-image]");

    let long_error = "E".repeat(1_200);
    store
        .update_turn_status(&turn.id, "completed", Some(&long_error))
        .expect("complete");
    let entries = store.list_durability_journal(&turn.id).expect("journal");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, "status");
    assert_eq!(entries[0].status, "completed");
    assert!(entries[0].checkpoint_json.len() < 1_000);
    let summary: serde_json::Value =
        serde_json::from_str(&entries[0].checkpoint_json).expect("summary json");
    assert!(summary["summary"]
        .as_str()
        .is_some_and(|text| text.contains("completed")));
    assert!(summary["error"]
        .as_str()
        .is_some_and(|text| text.len() <= DURABILITY_TERMINAL_SUMMARY_CHARS));

    let second = store
        .create_turn("/project", "main", None, "human", "running")
        .expect("second turn");
    store
        .append_durability_journal(
            "/project",
            None,
            &second.id,
            "request",
            "running",
            &serde_json::json!({ "request": { "question": "second question" } }),
        )
        .expect("second request");
    store
        .append_durability_journal("/project", None, &second.id, "resume", "running", &raw)
        .expect("second resume");
    store
        .append_durability_journal(
            "/project",
            None,
            &second.id,
            "status",
            "failed",
            &serde_json::json!({ "error": long_error }),
        )
        .expect("terminal status");
    let entries = store.list_durability_journal(&second.id).expect("journal");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, "status");
    assert_eq!(entries[0].status, "failed");
    assert!(!entries[0].checkpoint_json.contains("second question"));
    assert!(entries[0].checkpoint_json.len() < 1_000);
}

#[test]
fn prune_durability_journal_keeps_suspended_and_prunes_orphans_and_old_terminal_rows() {
    let dir = TestDir::new("journal-prune");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let suspended = store
        .create_turn("/project", "main", None, "human", "suspended")
        .expect("suspended");
    store
        .append_durability_journal(
            "/project",
            None,
            &suspended.id,
            "request",
            "running",
            &serde_json::json!({ "request": { "question": "keep suspended" } }),
        )
        .expect("suspended checkpoint");

    let legacy = store
        .create_turn("/project", "main", None, "human", "completed")
        .expect("legacy completed");
    store
        .append_durability_journal(
            "/project",
            None,
            &legacy.id,
            "request",
            "running",
            &serde_json::json!({ "request": { "question": "legacy completed" } }),
        )
        .expect("legacy request");
    store
        .append_durability_journal(
            "/project",
            None,
            &legacy.id,
            "resume",
            "running",
            &serde_json::json!({ "attempt": 2 }),
        )
        .expect("legacy resume");

    let old_failed = store
        .create_turn("/project", "main", None, "human", "failed")
        .expect("old failed");
    store
        .append_durability_journal(
            "/project",
            None,
            &old_failed.id,
            "request",
            "running",
            &serde_json::json!({ "request": { "question": "old failed" } }),
        )
        .expect("old failed request");
    store
        .append_durability_journal(
            "/project",
            None,
            "trn_orphan",
            "request",
            "running",
            &serde_json::json!({ "request": { "question": "orphan" } }),
        )
        .expect("orphan");
    {
        let connection = store.lock();
        connection
            .execute(
                "UPDATE durability_journal
                 SET created_at = '2020-01-01T00:00:00+00:00'
                 WHERE turn_id = ?1",
                [old_failed.id.as_str()],
            )
            .expect("age old failed");
    }

    let affected = store
        .prune_durability_journal_before("2020-06-01T00:00:00+00:00")
        .expect("prune");
    assert!(affected > 0);
    let legacy_rows = store.list_durability_journal(&legacy.id).expect("journal");
    assert_eq!(
        legacy_rows.len(),
        1,
        "legacy terminal turn compacts to one summary"
    );
    assert!(!legacy_rows[0].checkpoint_json.contains("legacy completed"));
    assert!(legacy_rows[0].checkpoint_json.contains("summary"));
    let old_rows = store
        .list_durability_journal(&old_failed.id)
        .expect("journal");
    assert!(old_rows.is_empty(), "old terminal rows are pruned");
    assert!(store
        .list_durability_journal("trn_orphan")
        .expect("journal")
        .is_empty());
    let suspended_rows = store
        .list_durability_journal(&suspended.id)
        .expect("journal");
    assert_eq!(suspended_rows.len(), 1);
    assert!(suspended_rows[0].checkpoint_json.contains("keep suspended"));
}

#[test]
fn opening_store_prunes_legacy_terminal_and_orphan_journal_rows_automatically() {
    let dir = TestDir::new("journal-open-prune");
    let db = dir.path().join("fnscope.db");
    let suspended_id;
    let failed_id;
    {
        let store = Store::open(&db).expect("open store");
        let suspended = store
            .create_turn("/project", "main", None, "human", "suspended")
            .expect("suspended");
        suspended_id = suspended.id.clone();
        store
            .append_durability_journal(
                "/project",
                None,
                &suspended_id,
                "request",
                "running",
                &serde_json::json!({ "request": { "question": "still recoverable" } }),
            )
            .expect("suspended checkpoint");
        let failed = store
            .create_turn("/project", "main", None, "human", "failed")
            .expect("failed");
        failed_id = failed.id.clone();
        store
            .append_durability_journal(
                "/project",
                None,
                &failed_id,
                "request",
                "running",
                &serde_json::json!({
                    "request": {
                        "question": "expired",
                        "image": "data:image/png;base64,SECRET_IMAGE"
                    }
                }),
            )
            .expect("failed checkpoint");
        store
            .append_durability_journal(
                "/project",
                None,
                "trn_orphan_open",
                "request",
                "running",
                &serde_json::json!({ "request": { "question": "orphan" } }),
            )
            .expect("orphan");
        let connection = store.lock();
        connection
            .execute(
                "UPDATE durability_journal
                 SET created_at = '2020-01-01T00:00:00+00:00'
                 WHERE turn_id = ?1",
                [failed_id.as_str()],
            )
            .expect("age failed");
    }
    let reopened = Store::open(&db).expect("reopen store");
    let suspended_rows = reopened
        .list_durability_journal(&suspended_id)
        .expect("suspended journal");
    assert_eq!(suspended_rows.len(), 1);
    assert!(suspended_rows[0]
        .checkpoint_json
        .contains("still recoverable"));
    assert!(reopened
        .list_durability_journal(&failed_id)
        .expect("failed journal")
        .is_empty());
    assert!(reopened
        .list_durability_journal("trn_orphan_open")
        .expect("orphan journal")
        .is_empty());
}
