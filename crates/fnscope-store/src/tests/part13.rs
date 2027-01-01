use super::*;

#[test]
fn agent_session_update_changes_only_named_fields() {
    let dir = TestDir::new("agent-session-update");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut original = sample_agent_session("/projects/update", "fs_update");
    original.updated_at = "2020-01-01T00:00:00Z".to_owned();
    let stored = store.register_agent_session(&original).expect("register");
    store
        .update_agent_session(
            "/projects/update",
            &stored.id,
            Some("completed"),
            Some("Done"),
            None,
            None,
        )
        .expect("first update");
    let updated = store
        .get_agent_session("/projects/update", &stored.id)
        .expect("get")
        .expect("row");
    assert_eq!(updated.status, "completed");
    assert_eq!(updated.label, "Done");
    assert_eq!(updated.external_session_id, stored.external_session_id);
    assert_eq!(updated.event_scope_id, stored.event_scope_id);
    assert_eq!(updated.model, stored.model);
    assert_ne!(updated.updated_at, stored.updated_at);

    store
        .update_agent_session(
            "/projects/update",
            &stored.id,
            None,
            None,
            Some("ext_2"),
            Some("s9"),
        )
        .expect("second update");
    let updated = store
        .get_agent_session("/projects/update", &stored.id)
        .expect("get")
        .expect("row");
    assert_eq!(updated.status, "completed", "an unnamed field must stay");
    assert_eq!(updated.label, "Done", "an unnamed field must stay");
    assert_eq!(updated.external_session_id.as_deref(), Some("ext_2"));
    assert_eq!(updated.event_scope_id, "s9");
}

#[test]
fn agent_session_update_rejects_unknown_ids() {
    let dir = TestDir::new("agent-session-missing");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    assert!(store
        .update_agent_session(
            "/projects/none",
            "fs_missing",
            Some("idle"),
            None,
            None,
            None
        )
        .is_err());
    let stored = store
        .register_agent_session(&sample_agent_session("/projects/known", "fs_known"))
        .expect("register");
    assert!(
        store
            .update_agent_session(
                "/projects/other",
                &stored.id,
                Some("idle"),
                None,
                None,
                None
            )
            .is_err(),
        "a session id is only valid inside its own project"
    );
}

#[test]
fn forget_removes_agent_sessions_for_the_project() {
    let (_dir, store, root) = project_with_store("agent-session-forget");
    let key = canonical_root(&root).expect("canonical root");
    let scope_id = scope_id_for_root(&key);
    store
        .register_agent_session(&sample_agent_session(&scope_id, "fs_gone"))
        .expect("register project session");
    store
        .register_agent_session(&sample_agent_session("/projects/elsewhere", "fs_kept"))
        .expect("register other session");
    assert!(store.forget(&root).expect("forget"));
    assert!(store
        .list_agent_sessions(&scope_id)
        .expect("list")
        .is_empty());
    assert_eq!(
        store
            .list_agent_sessions("/projects/elsewhere")
            .expect("other list")
            .len(),
        1,
        "forget must not touch another project's sessions"
    );
}

#[test]
fn schema_26_has_the_agent_sessions_table_and_indexes() {
    let dir = TestDir::new("schema-26-sessions");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let connection = store.lock();
    let table: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'agent_sessions'",
            [],
            |row| row.get(0),
        )
        .expect("count table");
    assert_eq!(table, 1, "agent_sessions must exist");
    for index in ["agent_sessions_project", "agent_sessions_engine_owner"] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [index],
                |row| row.get(0),
            )
            .expect("count index");
        assert_eq!(count, 1, "{index} must exist");
    }
}

#[test]
fn schema_27_has_the_watcher_tables_and_indexes() {
    let dir = TestDir::new("schema-27-watchers");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let connection = store.lock();
    assert!(STORE_SCHEMA_VERSION >= 27);
    for table in ["watcher_profiles", "watcher_scope_state", "open_findings"] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count table");
        assert_eq!(count, 1, "{table} must exist");
    }
    for index in [
        "watcher_scope_state_project",
        "open_findings_project_watcher",
    ] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [index],
                |row| row.get(0),
            )
            .expect("count index");
        assert_eq!(count, 1, "{index} must exist");
    }
}

#[test]
fn watcher_profile_round_trips_and_updates_partially() {
    let dir = TestDir::new("watcher-profile");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut profile = sample_watcher_profile("Watcher");
    profile.updated_at = "2020-01-01T00:00:00Z".to_owned();
    let created = store.create_watcher_profile(&profile).expect("create");
    assert!(created.id.starts_with("wat_"), "got {:?}", created.id);
    assert!(!created.created_at.is_empty(), "created_at must be filled");
    assert_eq!(created.updated_at, profile.updated_at);
    assert_eq!(
        store.get_watcher_profile(&created.id).expect("get"),
        Some(created.clone())
    );
    let listed = store.list_watcher_profiles().expect("list");
    assert_eq!(
        listed.len(),
        3,
        "two built-in profiles plus the created one"
    );
    assert_eq!(listed.last(), Some(&created));
    assert!(store
        .get_watcher_profile("wat_missing")
        .expect("missing")
        .is_none());

    store
        .update_watcher_profile(
            &created.id,
            Some("Renamed"),
            Some(false),
            None,
            Some("gpt-5"),
            None,
            Some("New instructions"),
            None,
            Some("audit_only"),
            Some(45),
            Some(false),
            None,
        )
        .expect("update");
    let updated = store
        .get_watcher_profile(&created.id)
        .expect("get updated")
        .expect("row");
    assert_eq!(updated.name, "Renamed");
    assert!(!updated.enabled);
    assert_eq!(updated.engine_id, created.engine_id);
    assert_eq!(updated.model.as_deref(), Some("gpt-5"));
    assert_eq!(updated.thinking, created.thinking);
    assert_eq!(updated.instructions, "New instructions");
    assert_eq!(updated.allowed_tools_json, created.allowed_tools_json);
    assert_eq!(updated.mode, "audit_only");
    assert_eq!(updated.countdown_seconds, 45);
    assert!(!updated.presence_aware);
    assert_eq!(updated.max_consecutive_turns, created.max_consecutive_turns);
    assert_eq!(updated.session_policy, created.session_policy);
    assert_eq!(updated.created_at, created.created_at);
    assert_ne!(updated.updated_at, created.updated_at);

    // Present-but-empty model/thinking clear the overrides; absent fields stay.
    store
        .update_watcher_profile(
            &created.id,
            None,
            None,
            None,
            Some(""),
            Some("   "),
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("clear overrides");
    let cleared = store
        .get_watcher_profile(&created.id)
        .expect("get cleared")
        .expect("row");
    assert_eq!(cleared.model, None);
    assert_eq!(cleared.thinking, None);
    assert_eq!(cleared.name, "Renamed");
    assert_eq!(cleared.mode, "audit_only");

    assert!(store
        .update_watcher_profile(
            "wat_missing",
            Some("Ghost"),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .is_err());

    store.delete_watcher_profile(&created.id).expect("delete");
    assert!(store
        .get_watcher_profile(&created.id)
        .expect("after delete")
        .is_none());
    let remaining = store.list_watcher_profiles().expect("remaining list");
    assert_eq!(remaining.len(), 2);
    assert!(!remaining.iter().any(|profile| profile.id == created.id));
}

#[test]
fn watcher_scope_enable_is_idempotent_and_keeps_fields() {
    let dir = TestDir::new("watcher-scope");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    {
        let connection = store.lock();
        connection
            .execute(
                "INSERT INTO watcher_scope_state
                         (project_scope_id, watcher_id, enabled, last_session_id,
                          consecutive_turns, last_finding, updated_at)
                     VALUES (?1, ?2, 0, ?3, 3, ?4, ?5)",
                rusqlite::params![
                    "/projects/one",
                    "wat_a",
                    "fs_session",
                    "finding:1",
                    "2026-12-19T08:00:00Z"
                ],
            )
            .expect("seed scope state");
    }

    store
        .set_watcher_scope_enabled("/projects/one", "wat_a", true)
        .expect("enable");
    let enabled = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get")
        .expect("row");
    assert!(enabled.enabled);
    assert_eq!(enabled.last_session_id.as_deref(), Some("fs_session"));
    assert_eq!(enabled.consecutive_turns, 3);
    assert_eq!(enabled.last_finding.as_deref(), Some("finding:1"));
    assert_ne!(enabled.updated_at, "2026-12-19T08:00:00Z");

    store
        .set_watcher_scope_enabled("/projects/one", "wat_a", true)
        .expect("enable again");
    assert_eq!(
        store
            .list_watcher_scope_states("/projects/one")
            .expect("list")
            .len(),
        1,
        "enabling twice must not duplicate the row"
    );

    store
        .set_watcher_scope_enabled("/projects/one", "wat_a", false)
        .expect("disable");
    let disabled = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get")
        .expect("row");
    assert!(!disabled.enabled);
    assert_eq!(disabled.last_session_id, enabled.last_session_id);
    assert_eq!(disabled.consecutive_turns, enabled.consecutive_turns);
    assert_eq!(disabled.last_finding, enabled.last_finding);
    assert!(store
        .get_watcher_scope_state("/projects/other", "wat_a")
        .expect("other")
        .is_none());
}

#[test]
fn reset_watcher_scope_state_clears_row_and_creates_missing() {
    let dir = TestDir::new("watcher-scope-reset");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    {
        let connection = store.lock();
        connection
            .execute(
                "INSERT INTO watcher_scope_state
                         (project_scope_id, watcher_id, enabled, last_session_id,
                          consecutive_turns, last_finding, updated_at)
                     VALUES (?1, ?2, 1, ?3, 4, ?4, ?5)",
                rusqlite::params![
                    "/projects/one",
                    "wat_a",
                    "fs_session",
                    "finding:1",
                    "2026-12-19T08:00:00Z"
                ],
            )
            .expect("seed scope state");
    }

    store
        .reset_watcher_scope_state("/projects/one", "wat_a")
        .expect("reset");
    let reset = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get")
        .expect("row");
    assert!(reset.enabled, "a reset must keep the enabled flag");
    assert_eq!(reset.last_session_id, None);
    assert_eq!(reset.consecutive_turns, 0);
    assert_eq!(reset.last_finding, None);
    assert_ne!(reset.updated_at, "2026-12-19T08:00:00Z");

    store
        .reset_watcher_scope_state("/projects/one", "wat_missing")
        .expect("reset missing");
    let created = store
        .get_watcher_scope_state("/projects/one", "wat_missing")
        .expect("get missing")
        .expect("row");
    assert!(!created.enabled, "a created reset row starts disabled");
    assert_eq!(created.last_session_id, None);
    assert_eq!(created.consecutive_turns, 0);
    assert_eq!(created.last_finding, None);
    assert!(!created.updated_at.is_empty());
}
