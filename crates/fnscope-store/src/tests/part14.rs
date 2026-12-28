use super::*;

#[test]
fn turns_round_trip_lifecycle_binding_and_scope_lookup() {
    let dir = TestDir::new("turns-round-trip");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let queued = store
        .create_turn(
            "/projects/one",
            "main",
            Some("watcher:wat_a"),
            "watcher",
            "queued",
        )
        .expect("create queued turn");
    assert!(queued.id.starts_with("trn_"));
    assert_eq!(queued.status, "queued");
    assert_eq!(queued.origin.as_deref(), Some("watcher:wat_a"));
    store
        .update_turn_status(&queued.id, "running", None)
        .expect("mark running");
    let running = store.get_turn(&queued.id).expect("get").expect("turn");
    assert_eq!(running.status, "running");
    assert!(running.started_at.is_some());

    store
        .bind_turn(&queued.id, "as_main", 4, 5, "s5")
        .expect("bind turn");
    let bound = store
        .get_turn(&queued.id)
        .expect("get bound")
        .expect("turn");
    assert_eq!(bound.assistant_session_id.as_deref(), Some("as_main"));
    assert_eq!(bound.user_seq, Some(4));
    assert_eq!(bound.assistant_seq, Some(5));
    assert_eq!(bound.scope_id.as_deref(), Some("s5"));
    let by_scope = store
        .turn_for_scope("as_main", "s5")
        .expect("find scope")
        .expect("turn by scope");
    assert_eq!(by_scope.id, queued.id);
    let child = store
        .turn_for_scope("as_main", "s5.1")
        .expect("find child")
        .expect("parent turn for child scope");
    assert_eq!(child.id, queued.id);

    store
        .update_turn_status(&queued.id, "completed", None)
        .expect("finish");
    let finished = store
        .get_turn(&queued.id)
        .expect("get finished")
        .expect("turn");
    assert_eq!(finished.status, "completed");
    assert!(finished.finished_at.is_some());

    let stale = store
        .create_turn("/projects/two", "main", None, "human", "running")
        .expect("create stale");
    assert_eq!(
        store
            .interrupt_dangling_turns()
            .expect("interrupt dangling"),
        1
    );
    let interrupted = store
        .get_turn(&stale.id)
        .expect("get interrupted")
        .expect("turn");
    assert_eq!(interrupted.status, "interrupted");
    assert!(interrupted
        .error
        .as_deref()
        .is_some_and(|text| text.contains("restarted")));

    assert_eq!(store.list_turns("/projects/one").expect("list").len(), 1);
    assert_eq!(store.list_turns("/projects/two").expect("list").len(), 1);
}

#[test]
fn schema_30_has_turns_table_and_forget_clears_project_turns() {
    let dir = TestDir::new("schema-30-turns");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let connection = store.lock();
    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'turns'",
            [],
            |row| row.get(0),
        )
        .expect("count turns table");
    assert_eq!(count, 1);
    drop(connection);

    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    store
        .create_project(&target, &sample_blueprint())
        .expect("create project");
    let root = canonical_root(&target).expect("canonical root");
    store
        .create_turn(&root, "main", None, "human", "completed")
        .expect("create turn");
    assert!(store.forget(&target).expect("forget"));
    assert!(store
        .list_turns(&root)
        .expect("list after forget")
        .is_empty());
}

#[test]
fn schema_31_has_session_inbox_and_helpers_keep_fifo_steer_priority_and_forget_cleanup() {
    let dir = TestDir::new("schema-31-session-inbox");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    store
        .create_project(&target, &sample_blueprint())
        .expect("create project");
    let root = canonical_root(&target).expect("canonical root");
    let session = store
        .get_or_create_assistant_session(&root)
        .expect("session");
    let first = store
        .admit_session_inbox(&session.id, &root, "main", "queue", "first", "{}")
        .expect("admit first");
    let second = store
        .admit_session_inbox(&session.id, &root, "main", "queue", "second", "{}")
        .expect("admit second");
    let steer = store
        .admit_session_inbox(&session.id, &root, "main", "steer", "guide", "{}")
        .expect("admit steer");
    assert_eq!((first.seq, second.seq, steer.seq), (1, 2, 3));
    assert_eq!(
        store
            .list_session_inbox(&session.id)
            .expect("list")
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second", "guide"]
    );

    let promoted = store
        .promote_session_inbox(&session.id)
        .expect("promote")
        .expect("steer wins");
    assert_eq!(promoted.text, "guide");
    let updated = store
        .update_session_inbox_delivery(&second.id, "steer")
        .expect("update")
        .expect("row");
    assert_eq!(updated.delivery, "steer");
    let promoted = store
        .promote_session_inbox(&session.id)
        .expect("promote")
        .expect("steer promoted");
    assert_eq!(promoted.id, second.id);
    assert_eq!(
        store
            .list_session_inbox(&session.id)
            .expect("list remaining")
            .len(),
        1
    );
    assert_eq!(
        store
            .pending_session_inbox_sessions()
            .expect("pending sessions")
            .len(),
        1
    );
    let cancelled = store
        .cancel_session_inbox(&first.id)
        .expect("cancel")
        .expect("cancelled");
    assert_eq!(cancelled.text, "first");
    assert!(store
        .cancel_session_inbox(&first.id)
        .expect("recancel")
        .is_none());
    assert!(store
        .list_session_inbox(&session.id)
        .expect("empty inbox")
        .is_empty());

    let pending = store
        .admit_session_inbox(&session.id, &root, "main", "queue", "forget me", "{}")
        .expect("admit pending");
    assert!(store.forget(&target).expect("forget"));
    assert!(store
        .get_session_inbox(&pending.id)
        .expect("get after forget")
        .is_none());
}

#[test]
fn record_watcher_manual_run_preserves_enablement() {
    let dir = TestDir::new("watcher-manual-scope-record");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .record_watcher_manual_run(
            "/projects/one",
            "wat_absent",
            Some("fs_manual"),
            0,
            Some("complete: all clear"),
        )
        .expect("record absent row");
    let created = store
        .get_watcher_scope_state("/projects/one", "wat_absent")
        .expect("get")
        .expect("row");
    assert!(
        !created.enabled,
        "a manual run on an absent row must not enable it"
    );
    assert_eq!(created.last_session_id.as_deref(), Some("fs_manual"));
    assert_eq!(created.consecutive_turns, 0);
    assert_eq!(created.last_finding.as_deref(), Some("complete: all clear"));

    store
        .set_watcher_scope_enabled("/projects/one", "wat_on", true)
        .expect("enable");
    store
        .record_watcher_scope_run("/projects/one", "wat_on", Some("fs_old"), 2, Some("old"))
        .expect("seed turns");
    store
        .record_watcher_manual_run(
            "/projects/one",
            "wat_on",
            Some("fs_new"),
            2,
            Some("nudge: review"),
        )
        .expect("record manual on enabled row");
    let enabled = store
        .get_watcher_scope_state("/projects/one", "wat_on")
        .expect("get")
        .expect("row");
    assert!(enabled.enabled, "manual run keeps an enabled row enabled");
    assert_eq!(enabled.consecutive_turns, 2);
    assert_eq!(enabled.last_session_id.as_deref(), Some("fs_new"));
    assert_eq!(enabled.last_finding.as_deref(), Some("nudge: review"));

    store
        .set_watcher_scope_enabled("/projects/one", "wat_off", false)
        .expect("disable");
    store
        .record_watcher_manual_run("/projects/one", "wat_off", None, 0, Some("halt: x"))
        .expect("record manual on disabled row");
    let disabled = store
        .get_watcher_scope_state("/projects/one", "wat_off")
        .expect("get")
        .expect("row");
    assert!(
        !disabled.enabled,
        "manual run keeps a disabled row disabled"
    );
}

#[test]
fn record_watcher_scope_run_tracks_session_counter_and_finding() {
    let dir = TestDir::new("watcher-scope-record");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .record_watcher_scope_run(
            "/projects/one",
            "wat_a",
            Some("fs_wat"),
            2,
            Some("nudge: fix"),
        )
        .expect("record new row");
    let created = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get")
        .expect("row");
    assert!(
        created.enabled,
        "a recorded run implies the watcher is in use"
    );
    assert_eq!(created.last_session_id.as_deref(), Some("fs_wat"));
    assert_eq!(created.consecutive_turns, 2);
    assert_eq!(created.last_finding.as_deref(), Some("nudge: fix"));

    store
        .set_watcher_scope_enabled("/projects/one", "wat_a", false)
        .expect("disable");
    store
        .record_watcher_scope_run(
            "/projects/one",
            "wat_a",
            Some("fs_wat2"),
            3,
            Some("halt: broken"),
        )
        .expect("record existing row");
    let updated = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get updated")
        .expect("row");
    assert!(
        !updated.enabled,
        "recording a run must not re-enable a disabled row"
    );
    assert_eq!(updated.last_session_id.as_deref(), Some("fs_wat2"));
    assert_eq!(updated.consecutive_turns, 3);
    assert_eq!(updated.last_finding.as_deref(), Some("halt: broken"));
}

#[test]
fn reset_watcher_turns_clears_only_one_project_and_keeps_sessions() {
    let dir = TestDir::new("watcher-scope-turns");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .record_watcher_scope_run("/projects/one", "wat_a", Some("fs_a"), 4, Some("f"))
        .expect("seed a");
    store
        .record_watcher_scope_run("/projects/one", "wat_b", Some("fs_b"), 2, Some("g"))
        .expect("seed b");
    store
        .record_watcher_scope_run("/projects/two", "wat_a", Some("fs_c"), 5, Some("h"))
        .expect("seed other project");

    store
        .reset_watcher_turns_for_project("/projects/one")
        .expect("reset turns");
    let a = store
        .get_watcher_scope_state("/projects/one", "wat_a")
        .expect("get a")
        .expect("row a");
    assert_eq!(a.consecutive_turns, 0);
    assert_eq!(a.last_session_id.as_deref(), Some("fs_a"));
    assert_eq!(a.last_finding.as_deref(), Some("f"));
    assert!(a.enabled);
    let other = store
        .get_watcher_scope_state("/projects/two", "wat_a")
        .expect("get other")
        .expect("row other");
    assert_eq!(
        other.consecutive_turns, 5,
        "another project keeps its counter"
    );
}

#[test]
fn delete_agent_session_by_owner_is_scoped_to_project_and_owner() {
    let dir = TestDir::new("watcher-delete-agent-session");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let row = |project: &str, owner: &str| AgentSession {
        id: String::new(),
        project_scope_id: project.to_owned(),
        session_kind: "watcher".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some(owner.to_owned()),
        engine_id: "builtin".to_owned(),
        external_session_id: None,
        event_scope_id: "s1".to_owned(),
        label: "Watcher".to_owned(),
        interaction_mode: "supervised".to_owned(),
        model: None,
        thinking: None,
        status: "idle".to_owned(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    let first = store
        .register_agent_session(&row("/projects/one", "watcher:wat_a"))
        .expect("first session");
    let other_owner = store
        .register_agent_session(&row("/projects/one", "watcher:wat_b"))
        .expect("other owner");
    let other_project = store
        .register_agent_session(&row("/projects/two", "watcher:wat_a"))
        .expect("other project");

    assert_eq!(
        store
            .delete_agent_session_by_owner("/projects/one", "watcher:wat_a")
            .expect("delete"),
        true
    );
    assert!(store
        .get_agent_session("/projects/one", &first.id)
        .expect("read deleted")
        .is_none());
    assert!(store
        .get_agent_session("/projects/one", &other_owner.id)
        .expect("read other owner")
        .is_some());
    assert!(store
        .get_agent_session("/projects/two", &other_project.id)
        .expect("read other project")
        .is_some());
    assert_eq!(
        store
            .delete_agent_session_by_owner("/projects/one", "watcher:wat_a")
            .expect("delete again"),
        false,
        "a missing row is not an error"
    );
}
