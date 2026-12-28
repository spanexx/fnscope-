use super::*;

#[test]
fn assistant_culture_can_be_replaced_without_deleting_messages() {
    let dir = TestDir::new("assistant-culture");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/culture")
        .expect("session");
    store
        .append_assistant_message(&session.id, "user", "keep me", "complete", None, None)
        .expect("message");

    store
        .set_assistant_culture(&session.id, r#"{"entities":["FnGraph"]}"#)
        .expect("set culture");
    let updated = store
        .get_or_create_assistant_session("/projects/culture")
        .expect("reload");
    assert_eq!(updated.culture_notes, r#"{"entities":["FnGraph"]}"#);
    assert_eq!(
        store
            .list_assistant_messages(&session.id, 10)
            .expect("archive")
            .len(),
        1
    );
    assert!(store.set_assistant_culture("as_missing", "{}").is_err());
}

#[test]
fn assistant_forget_cascades_to_sessions_and_messages() {
    let dir = TestDir::new("assistant-forget");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let summary = store
        .upsert_graph(&target, "project", "orders", "", &sample_graph())
        .expect("scan");
    let session = store
        .get_or_create_assistant_session(&summary.root)
        .expect("session");
    store
        .append_assistant_message(&session.id, "user", "hello", "complete", None, None)
        .expect("message");

    assert!(store.forget(&target).expect("forget"));
    let recreated = store
        .get_or_create_assistant_session(&summary.root)
        .expect("recreate");
    assert_ne!(recreated.id, session.id, "the old session must be gone");
    assert!(store
        .list_assistant_messages(&recreated.id, 10)
        .expect("list")
        .is_empty());
}

#[test]
fn forgetting_one_project_keeps_another_projects_scopes_with_the_same_id() {
    let dir = TestDir::new("agent-forget-isolated");
    let first_root = dir.path().join("first");
    let second_root = dir.path().join("second");
    fs::create_dir_all(&first_root).expect("first root");
    fs::create_dir_all(&second_root).expect("second root");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = store
        .upsert_graph(&first_root, "first", "first", "", &sample_graph())
        .expect("first graph");
    let second = store
        .upsert_graph(&second_root, "second", "second", "", &sample_graph())
        .expect("second graph");
    let first_session = store
        .get_or_create_assistant_session(&first.root)
        .expect("first session");
    let second_session = store
        .get_or_create_assistant_session(&second.root)
        .expect("second session");
    for (session_id, kind) in [(&first_session.id, "first"), (&second_session.id, "second")] {
        store
            .open_agent_scope("s2", session_id, 2, None, "build", "Execution Scope")
            .expect("open scope");
        store
            .append_agent_event(session_id, "s2", "ScopeOpened", None, "{}")
            .expect("event");
        store
            .append_agent_trace(session_id, "s2", "turn.start", kind, None)
            .expect("trace");
    }

    assert!(store.forget(&first_root).expect("forget first"));
    assert!(store
        .get_agent_scope(&first_session.id, "s2")
        .expect("first scope")
        .is_none());
    assert!(store
        .list_agent_events(&first_session.id, "s2", 0)
        .expect("first events")
        .is_empty());
    assert!(store
        .list_agent_traces(&first_session.id, "s2", 0)
        .expect("first traces")
        .is_empty());
    assert_eq!(
        store
            .get_agent_scope(&second_session.id, "s2")
            .expect("second scope")
            .expect("row")
            .session_id,
        second_session.id
    );
    assert_eq!(
        store
            .list_agent_events(&second_session.id, "s2", 0)
            .expect("second events")
            .len(),
        1
    );
    assert_eq!(
        store
            .list_agent_traces(&second_session.id, "s2", 0)
            .expect("second traces")[0]
            .message,
        "second"
    );
    assert_eq!(
        store
            .agent_scope_ids_for_root(&second_root)
            .expect("second ids"),
        vec!["s2".to_owned()]
    );
}

#[test]
fn agent_scope_ids_for_root_are_scoped_to_one_project_archive() {
    let dir = TestDir::new("assistant-scope-ids");
    let first_root = dir.path().join("first");
    let second_root = dir.path().join("second");
    fs::create_dir_all(&first_root).expect("first root");
    fs::create_dir_all(&second_root).expect("second root");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first_session = store
        .get_or_create_assistant_session(&canonical_root(&first_root).expect("canonical"))
        .expect("first session");
    store
        .open_agent_scope("s1", &first_session.id, 1, None, "build", "Execution Scope")
        .expect("first scope");
    store
        .open_agent_scope("s2.1", &first_session.id, 1, Some("s1"), "plan", "child")
        .expect("first child");
    let second_session = store
        .get_or_create_assistant_session(&canonical_root(&second_root).expect("canonical"))
        .expect("second session");
    store
        .open_agent_scope(
            "s9",
            &second_session.id,
            9,
            None,
            "build",
            "Execution Scope",
        )
        .expect("second scope");
    assert_eq!(
        store
            .agent_scope_ids_for_root(&first_root)
            .expect("first ids"),
        vec!["s1".to_owned(), "s2.1".to_owned()]
    );
    assert_eq!(
        store
            .agent_scope_ids_for_root(&second_root)
            .expect("second ids"),
        vec!["s9".to_owned()]
    );
    assert!(store
        .agent_scope_ids_for_root(&dir.path().join("missing"))
        .expect("missing ids")
        .is_empty());
}

#[test]
fn a_reply_reference_round_trips_through_the_archive() {
    let dir = TestDir::new("assistant-reply");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/reply")
        .expect("session");
    let question = store
        .append_assistant_message(&session.id, "user", "what changed?", "complete", None, None)
        .expect("question");
    store
        .append_assistant_message(
            &session.id,
            "user",
            "Make it stricter.",
            "complete",
            None,
            None,
        )
        .expect("reply");
    store
        .set_assistant_reply(&session.id, 2, Some(question.seq), Some("what changed?"))
        .expect("set reply");

    let messages = store
        .list_assistant_messages(&session.id, 10)
        .expect("list");
    assert_eq!(messages[1].reply_to_seq, Some(question.seq));
    assert_eq!(messages[1].reply_snippet.as_deref(), Some("what changed?"));
    assert_eq!(messages[0].reply_to_seq, None);
}

#[test]
fn schema_eleven_gains_the_reply_columns_in_place() {
    let dir = TestDir::new("assistant-reply-migrate");
    let path = dir.path().join("fnscope.db");
    {
        let store = Store::open(&path).expect("open store");
        let connection = store.lock();
        connection
            .execute(
                "ALTER TABLE assistant_messages DROP COLUMN reply_to_seq",
                [],
            )
            .expect("drop reply_to_seq");
        connection
            .execute(
                "ALTER TABLE assistant_messages DROP COLUMN reply_snippet",
                [],
            )
            .expect("drop reply_snippet");
        connection
            .execute(
                "UPDATE meta SET value = '11' WHERE key = 'schema_version'",
                [],
            )
            .expect("rewind version");
    }
    let store = Store::open(&path).expect("migrate the store");
    let connection = store.lock();
    let columns: Vec<String> = connection
        .prepare("PRAGMA table_info(assistant_messages)")
        .expect("prepare")
        .query_map([], |row| row.get::<_, String>(1))
        .expect("columns")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("read columns");
    assert!(columns.iter().any(|name| name == "reply_to_seq"));
    assert!(columns.iter().any(|name| name == "reply_snippet"));
}

#[test]
fn symbol_breadcrumbs_replace_and_filter_by_file() {
    let dir = TestDir::new("symbol-breadcrumbs");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let definition = SymbolBreadcrumb {
        root: "/workspace/agent".to_owned(),
        scope_id: "agent".to_owned(),
        symbol: "validate".to_owned(),
        def_file: "src/lib.rs".to_owned(),
        def_line: 3,
        visibility: "exported".to_owned(),
        kind: "definition".to_owned(),
        caller_file: None,
        caller_scope_id: None,
        caller_root: None,
        caller_line: None,
        caller_name: None,
        caller_id: None,
        preview: None,
        detail: None,
        untrusted_boundary: false,
        boundary_kind: None,
    };
    let mut caller = definition.clone();
    caller.kind = "caller".to_owned();
    caller.caller_file = Some("src/handler.rs".to_owned());
    caller.caller_scope_id = Some("server".to_owned());
    caller.caller_root = Some("/workspace/server".to_owned());
    caller.caller_line = Some(42);
    caller.caller_name = Some("handle_request".to_owned());
    caller.preview = Some("validate(input)".to_owned());
    caller.untrusted_boundary = true;
    caller.boundary_kind = Some("http".to_owned());
    store
        .replace_symbol_breadcrumbs(&[definition, caller])
        .expect("replace");

    assert_eq!(
        store
            .symbol_breadcrumbs("validate", None)
            .expect("all")
            .len(),
        2
    );
    let narrowed = store
        .symbol_breadcrumbs("validate", Some("src/handler.rs"))
        .expect("file");
    assert_eq!(narrowed.len(), 1);
    assert!(narrowed[0].untrusted_boundary);
    assert_eq!(narrowed[0].boundary_kind.as_deref(), Some("http"));
    assert_eq!(
        store
            .inbound_breadcrumbs("src/lib.rs")
            .expect("inbound")
            .len(),
        1
    );

    store.replace_symbol_breadcrumbs(&[]).expect("clear");
    assert!(store
        .symbol_breadcrumbs("validate", None)
        .expect("empty")
        .is_empty());
}

#[test]
fn schema_twenty_migrates_goal_tables_from_a_v18_store() {
    let dir = TestDir::new("goal-migrate");
    let db = dir.path().join("fnscope.db");
    {
        let store = Store::open(&db).expect("open store");
        let connection = store.lock();
        for table in [
            "plan_patches",
            "plans",
            "goal_revisions",
            "goals",
            "skills",
            "project_goal_state",
        ] {
            connection
                .execute(&format!("DROP TABLE IF EXISTS {table}"), [])
                .expect("drop new table");
        }
        connection
            .execute(
                "UPDATE meta SET value = '18' WHERE key = 'schema_version'",
                [],
            )
            .expect("rewind to 18");
    }
    let store = Store::open(&db).expect("reopen migrates");
    let connection = store.lock();
    let version: String = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .expect("version");
    assert_eq!(version, STORE_SCHEMA_VERSION.to_string());
    for table in [
        "goals",
        "goal_revisions",
        "skills",
        "plans",
        "plan_patches",
        "project_goal_state",
    ] {
        let exists: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("table lookup");
        assert_eq!(exists, 1, "{table} must exist after migration");
    }
}
