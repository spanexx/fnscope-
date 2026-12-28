use super::*;

#[test]
fn noop_rescan_keeps_revision_and_reports_unchanged() {
    let dir = TestDir::new("change-noop");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let graph = change_graph(vec![change_fn(
        "one",
        "one",
        "src/one.rs",
        'a',
        "fn one() {}",
    )]);
    let first = store
        .upsert_graph_from(&target, "project", "Project", "", &graph, "manual")
        .expect("first upsert");
    assert!(!first.unchanged);
    assert_eq!(first.revision, 1);
    assert!(first.event_id.is_some());

    let second = store
        .upsert_graph_from(&target, "project", "Project", "", &graph, "watcher")
        .expect("second upsert");
    assert!(second.unchanged);
    assert_eq!(second.revision, 1);
    assert!(second.event_id.is_none());
    let key = canonical_root(&target).expect("canonical root");
    assert_eq!(store.revision(&key).expect("revision"), Some(1));
    let (events, _) = store
        .list_project_changes(&target, false, 50)
        .expect("changes");
    assert_eq!(events.len(), 1, "the no-op must not record an event");
}

#[test]
fn change_ledger_keeps_the_newest_hundred_events() {
    let dir = TestDir::new("change-retention");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    for index in 0..105 {
        let functions: Vec<FnRecord> = (0..=index)
            .map(|n| {
                change_fn(
                    &format!("fn-{n}"),
                    &format!("fn_{n}"),
                    &format!("src/fn_{n}.rs"),
                    'a',
                    "fn body() {}",
                )
            })
            .collect();
        store
            .upsert_graph_from(
                &target,
                "project",
                "Project",
                "",
                &change_graph(functions),
                "watcher",
            )
            .expect("upsert");
    }
    let (events, _) = store
        .list_project_changes(&target, false, 200)
        .expect("list");
    assert_eq!(events.len(), 100);
    assert_eq!(events.first().expect("newest").revision, 105);
    assert_eq!(events.last().expect("oldest kept").revision, 6);
    let connection = store.lock();
    let rows: i64 = connection
        .query_row("SELECT COUNT(*) FROM graph_function_changes", [], |row| {
            row.get(0)
        })
        .expect("count rows");
    assert_eq!(rows, 100, "function rows must cascade with their events");
}

#[test]
fn changes_list_unreviewed_and_mark_reviewed() {
    let dir = TestDir::new("change-review");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = change_graph(vec![
        change_fn("one", "one", "src/one.rs", 'a', "fn one() {}"),
        change_fn("two", "two", "src/two.rs", 'b', "fn two() {}"),
    ]);
    store
        .upsert_graph_from(&target, "project", "Project", "", &first, "manual")
        .expect("first upsert");

    let (events, changes) = store
        .list_project_changes(&target, true, 50)
        .expect("unreviewed");
    assert_eq!(events.len(), 1);
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().all(|change| change.reviewed_at.is_none()));

    assert_eq!(
        store
            .mark_project_changes_reviewed(&target, None)
            .expect("review all"),
        2
    );
    let (_, unreviewed) = store
        .list_project_changes(&target, true, 50)
        .expect("after all");
    assert!(unreviewed.is_empty());
    let (_, reviewed) = store.list_project_changes(&target, false, 50).expect("all");
    assert_eq!(reviewed.len(), 2);
    assert!(reviewed.iter().all(|change| change.reviewed_at.is_some()));

    let second = change_graph(vec![
        change_fn("one", "one", "src/one.rs", 'a', "fn one() {}"),
        change_fn("two", "two", "src/two.rs", 'b', "fn two() { changed(); }"),
    ]);
    store
        .upsert_graph_from(&target, "project", "Project", "", &second, "manual")
        .expect("second upsert");
    let (_, pending) = store
        .list_project_changes(&target, true, 50)
        .expect("pending");
    assert_eq!(pending.len(), 1);
    let id = pending[0].function_id.clone();
    assert_eq!(
        store
            .mark_project_changes_reviewed(&target, Some(&[id]))
            .expect("review one"),
        1
    );
    let (_, left) = store.list_project_changes(&target, true, 50).expect("left");
    assert!(left.is_empty());

    assert!(store.forget(&target).expect("forget"));
    let connection = store.lock();
    for table in ["graph_change_events", "graph_function_changes"] {
        let count: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count ledger rows");
        assert_eq!(count, 0, "{table} must be empty after forget");
    }
}

#[test]
fn changed_step_ids_use_code_hash_and_new_ids() {
    let dir = TestDir::new("change-steps");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut before = change_fn(
        "steps",
        "steps",
        "src/steps.rs",
        'a',
        "fn steps() { let a = 1; let b = 2; }",
    );
    before.steps = vec![
        change_step("step-1", "let a = 1;", Some("hash-a")),
        change_step("step-2", "let b = 2;", Some("hash-b")),
    ];
    store
        .upsert_graph_from(
            &target,
            "project",
            "Project",
            "",
            &change_graph(vec![before]),
            "manual",
        )
        .expect("first upsert");

    let mut after = change_fn(
        "steps",
        "steps",
        "src/steps.rs",
        'b',
        "fn steps() { let a = 1; let c = 3; let b = 2; }",
    );
    after.steps = vec![
        change_step("step-1", "let a = 1;", Some("hash-a")),
        change_step("step-3", "let c = 3;", Some("hash-c")),
        change_step("step-2", "let b = 2;", Some("hash-b")),
    ];
    store
        .upsert_graph_from(
            &target,
            "project",
            "Project",
            "",
            &change_graph(vec![after]),
            "manual",
        )
        .expect("second upsert");

    let (_, changes) = store
        .list_project_changes(&target, false, 50)
        .expect("changes");
    let change = changes
        .iter()
        .find(|change| change.function_id == "steps")
        .expect("steps row");
    assert_eq!(change.change_kind, "modified");
    let step_ids: serde_json::Value = serde_json::from_str(
        change
            .changed_step_ids_json
            .as_deref()
            .expect("step ids json"),
    )
    .expect("parse step ids");
    assert_eq!(step_ids["added"], serde_json::json!(["step-3"]));
    assert_eq!(step_ids["removed"], serde_json::json!([]));
}

#[test]
fn agent_session_round_trips_every_field() {
    let dir = TestDir::new("agent-session-round-trip");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut session = sample_agent_session("/projects/one", "fs_roundtrip");
    session.session_kind = "subagent".to_owned();
    session.parent_session_id = Some("fs_parent".to_owned());
    session.parent_action_id = Some("call_7".to_owned());
    session.owner_key = Some("watcher:profile".to_owned());
    session.engine_id = "codex".to_owned();
    session.external_session_id = Some("ext_9".to_owned());
    session.event_scope_id = "s2.1".to_owned();
    session.label = "Child".to_owned();
    session.interaction_mode = "read_only".to_owned();
    session.model = Some("gpt-5".to_owned());
    session.thinking = Some("low".to_owned());
    session.status = "idle".to_owned();
    session.created_at = "2026-12-19T09:00:00Z".to_owned();
    session.updated_at = "2026-12-19T09:30:00Z".to_owned();

    let stored = store.register_agent_session(&session).expect("register");
    assert_eq!(stored, session);
    assert_eq!(
        store
            .get_agent_session("/projects/one", "fs_roundtrip")
            .expect("get"),
        Some(session.clone())
    );
    assert_eq!(
        store.list_agent_sessions("/projects/one").expect("list"),
        vec![session]
    );
    assert!(store
        .get_agent_session("/projects/other", "fs_roundtrip")
        .expect("other project")
        .is_none());
}

#[test]
fn owner_key_register_upserts_instead_of_duplicating() {
    let dir = TestDir::new("agent-session-owner");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut first = sample_agent_session("/projects/owner", "");
    first.owner_key = Some("watcher:profile".to_owned());
    first.updated_at = "2020-01-01T00:00:00Z".to_owned();
    let stored = store
        .register_agent_session(&first)
        .expect("first register");
    assert!(
        stored.id.starts_with("fs_"),
        "an empty id must be generated, got {:?}",
        stored.id
    );
    assert_eq!(stored.updated_at, first.updated_at);

    let mut second = first.clone();
    second.id = "fs_ignored".to_owned();
    second.label = "Renamed".to_owned();
    second.interaction_mode = "supervised".to_owned();
    second.model = Some("new-model".to_owned());
    second.thinking = Some("max".to_owned());
    second.status = "completed".to_owned();
    second.external_session_id = Some("ext_new".to_owned());
    second.event_scope_id = "s4".to_owned();
    let upserted = store.register_agent_session(&second).expect("upsert");
    assert_eq!(upserted.id, stored.id, "the owner row keeps its id");
    assert_eq!(
        upserted.created_at, stored.created_at,
        "the creation instant must survive an upsert"
    );
    assert_ne!(
        upserted.updated_at, stored.updated_at,
        "an upsert must refresh updated_at"
    );
    assert_eq!(upserted.label, "Renamed");
    assert_eq!(upserted.interaction_mode, "supervised");
    assert_eq!(upserted.model.as_deref(), Some("new-model"));
    assert_eq!(upserted.thinking.as_deref(), Some("max"));
    assert_eq!(upserted.status, "completed");
    assert_eq!(upserted.external_session_id.as_deref(), Some("ext_new"));
    assert_eq!(upserted.event_scope_id, "s4");
    assert_eq!(
        store
            .list_agent_sessions("/projects/owner")
            .expect("list")
            .len(),
        1,
        "the owner key must not duplicate the row"
    );

    let mut anonymous = sample_agent_session("/projects/owner", "fs_a");
    anonymous.owner_key = None;
    store
        .register_agent_session(&anonymous)
        .expect("anonymous one");
    anonymous.id = "fs_b".to_owned();
    store
        .register_agent_session(&anonymous)
        .expect("anonymous two");
    assert_eq!(
        store
            .list_agent_sessions("/projects/owner")
            .expect("list")
            .len(),
        3,
        "a missing owner key always inserts"
    );
}

#[test]
fn empty_agent_session_ids_are_generated_distinctly_and_keep_fields() {
    let dir = TestDir::new("agent-session-generated-id");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let template = sample_agent_session("/projects/generated", "");
    let first = store
        .register_agent_session(&template)
        .expect("first register");
    let second = store
        .register_agent_session(&template)
        .expect("second register");
    assert!(first.id.starts_with("fs_"), "got {:?}", first.id);
    assert!(second.id.starts_with("fs_"), "got {:?}", second.id);
    assert_ne!(
        first.id, second.id,
        "two empty ids must be generated distinctly"
    );
    assert_eq!(first.project_scope_id, template.project_scope_id);
    assert_eq!(first.session_kind, template.session_kind);
    assert_eq!(first.engine_id, template.engine_id);
    assert_eq!(first.label, template.label);
    assert_eq!(first.interaction_mode, template.interaction_mode);
    assert_eq!(first.status, template.status);
    assert_eq!(first.created_at, template.created_at);
    assert_eq!(first.updated_at, template.updated_at);
}

#[test]
fn agent_session_list_puts_main_first_then_oldest() {
    let dir = TestDir::new("agent-session-order");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut child_late = sample_agent_session("/projects/order", "fs_child_late");
    child_late.session_kind = "subagent".to_owned();
    child_late.created_at = "2026-12-19T10:00:00Z".to_owned();
    let mut main = sample_agent_session("/projects/order", "fs_main");
    main.created_at = "2026-12-19T11:00:00Z".to_owned();
    let mut child_early = sample_agent_session("/projects/order", "fs_child_early");
    child_early.session_kind = "watcher".to_owned();
    child_early.created_at = "2026-12-19T09:00:00Z".to_owned();
    for session in [&child_late, &main, &child_early] {
        store.register_agent_session(session).expect("register");
    }
    let ids: Vec<String> = store
        .list_agent_sessions("/projects/order")
        .expect("list")
        .into_iter()
        .map(|session| session.id)
        .collect();
    assert_eq!(ids, vec!["fs_main", "fs_child_early", "fs_child_late"]);
}
