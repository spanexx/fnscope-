use super::*;

#[test]
fn scope_id_for_root_is_stable_and_path_sensitive() {
    let first = scope_id_for_root("/projects/one");
    assert_eq!(first, scope_id_for_root("/projects/one"));
    assert!(first.starts_with("project-"));
    assert_ne!(first, scope_id_for_root("/projects/two"));
}

#[test]
fn suspend_dangling_subagent_sessions_sweeps_every_project() {
    let dir = TestDir::new("suspend-subagents-all");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    for (scope, id) in [
        ("project-aa4316ec85a1a5c7", "fs_stale_one"),
        ("project-c9272d831019ef21", "fs_stale_two"),
    ] {
        let mut row = sample_agent_session(scope, id);
        row.session_kind = "subagent".to_owned();
        row.status = "running".to_owned();
        store
            .register_agent_session(&row)
            .expect("register running");
    }
    let mut done = sample_agent_session("project-c9272d831019ef21", "fs_done");
    done.session_kind = "subagent".to_owned();
    done.status = "completed".to_owned();
    store.register_agent_session(&done).expect("register done");
    let mut main = sample_agent_session("project-c9272d831019ef21", "fs_main");
    main.status = "running".to_owned();
    store.register_agent_session(&main).expect("register main");

    assert_eq!(
        store.suspend_dangling_subagent_sessions().expect("sweep"),
        2
    );
    assert_eq!(
        store
            .get_agent_session("project-aa4316ec85a1a5c7", "fs_stale_one")
            .expect("get")
            .expect("row")
            .status,
        "suspended"
    );
    assert_eq!(
        store
            .get_agent_session("project-c9272d831019ef21", "fs_stale_two")
            .expect("get")
            .expect("row")
            .status,
        "suspended"
    );
    assert_eq!(
        store
            .get_agent_session("project-c9272d831019ef21", "fs_done")
            .expect("get")
            .expect("row")
            .status,
        "completed",
        "terminal rows stay untouched"
    );
    assert_eq!(
        store
            .get_agent_session("project-c9272d831019ef21", "fs_main")
            .expect("get")
            .expect("row")
            .status,
        "running",
        "only sub-agent rows are parked"
    );
}

#[test]
fn suspend_dangling_turns_parks_with_checkpoint_and_discard_is_explicit() {
    let dir = TestDir::new("suspend-turns");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let stale = store
        .create_turn("/projects/recover", "main", None, "human", "running")
        .expect("create stale");
    let queued = store
        .create_turn("/projects/recover", "main", None, "watcher", "queued")
        .expect("create queued");
    let parked = store.suspend_dangling_turns().expect("suspend");
    assert_eq!(parked.len(), 2);
    let row = store.get_turn(&stale.id).expect("get").expect("turn row");
    assert_eq!(row.status, "suspended");
    assert!(row
        .error
        .as_deref()
        .is_some_and(|text| text.contains("restarted")));
    let journal = store.list_durability_journal(&stale.id).expect("journal");
    assert!(journal.iter().any(|entry| entry.kind == "suspended"));
    assert!(store
        .turn_recovery_summary(&stale.id)
        .expect("summary")
        .is_some_and(|summary| summary.contains("parked")));
    assert_eq!(
        store
            .list_turns_by_status("/projects/recover", "suspended")
            .expect("list suspended")
            .len(),
        2
    );
    store
        .discard_turn(&queued.id, "discarded after review")
        .expect("discard");
    assert_eq!(
        store
            .get_turn(&queued.id)
            .expect("get")
            .expect("row")
            .status,
        "cancelled"
    );
    assert!(store.discard_turn(&queued.id, "again").is_err());
}

#[test]
fn agent_sessions_are_keyed_by_project_owner_and_engine() {
    let dir = TestDir::new("engine-keyed-sessions");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut builtin = sample_agent_session("/projects/keyed", "fs_builtin");
    builtin.owner_key = Some("subagent:worker-1".to_owned());
    builtin.engine_id = "builtin".to_owned();
    builtin.label = "Builtin worker".to_owned();
    store.register_agent_session(&builtin).expect("builtin");
    let mut opencode = builtin.clone();
    opencode.id = String::new();
    opencode.engine_id = "opencode".to_owned();
    opencode.label = "OpenCode worker".to_owned();
    store.register_agent_session(&opencode).expect("opencode");
    let rows = store
        .list_agent_sessions("/projects/keyed")
        .expect("list sessions");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.engine_id == "builtin"));
    assert!(rows.iter().any(|row| row.engine_id == "opencode"));
    builtin.label = "Builtin updated".to_owned();
    store.register_agent_session(&builtin).expect("update");
    let rows = store
        .list_agent_sessions("/projects/keyed")
        .expect("list updated");
    assert_eq!(rows.len(), 2, "same engine updates in place");
    assert!(rows
        .iter()
        .any(|row| row.engine_id == "builtin" && row.label == "Builtin updated"));
}

#[test]
fn wait_question_subagent_and_repl_rows_round_trip() {
    let dir = TestDir::new("orchestrator-rows");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let wait = store
        .create_session_wait(
            "/projects/orch",
            "as_main",
            "trn_1",
            "timer",
            &serde_json::json!({ "seconds": 5 }),
            Some("2026-12-30T12:00:00Z"),
        )
        .expect("wait");
    assert_eq!(store.list_session_waits("waiting").expect("waits").len(), 1);
    assert!(store
        .finish_session_wait(&wait.id, "fired", Some(&serde_json::json!({"woke":true})))
        .expect("finish wait"));
    assert!(!store
        .finish_session_wait(&wait.id, "fired", None)
        .expect("duplicate finish"));

    let question = store
        .create_ask_user_question(
            "/projects/orch",
            "as_main",
            "trn_1",
            &serde_json::json!({"question":"Pick one","options":[{"label":"A"}]}),
        )
        .expect("question");
    assert!(store
        .answer_ask_user_question(&question.id, "A", Some("A"))
        .expect("answer"));
    assert!(!store
        .answer_ask_user_question(&question.id, "B", None)
        .expect("duplicate answer"));
    let rows = store.list_ask_user_questions("as_main").expect("questions");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "answered");

    let msg = store
        .enqueue_subagent_message(
            "/projects/orch",
            "as_main",
            "fs_child",
            Some("trn_1"),
            "parent",
            "inspect auth",
        )
        .expect("message");
    assert_eq!(
        store
            .list_subagent_messages("fs_child")
            .expect("messages")
            .len(),
        1
    );
    assert!(store.deliver_subagent_message(&msg.id).expect("deliver"));

    store
        .put_repl_snapshot("as_main", "/projects/orch", "builtin", "{\"x\":1}")
        .expect("snapshot");
    let snapshot = store
        .get_repl_snapshot("as_main")
        .expect("get snapshot")
        .expect("row");
    assert_eq!(snapshot.snapshot_json, "{\"x\":1}");
    store.delete_repl_snapshot("as_main").expect("delete");
    assert!(store.get_repl_snapshot("as_main").expect("get").is_none());
}
