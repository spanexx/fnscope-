use super::*;

#[test]
fn reusing_a_scope_id_in_another_session_keeps_events_isolated() {
    let dir = TestDir::new("agent-scope-reuse");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = store
        .get_or_create_assistant_session("/projects/first")
        .expect("first session");
    store
        .open_agent_scope("s2", &first.id, 2, None, "build", "Execution Scope")
        .expect("open first");
    store
        .append_agent_event(&first.id, "s2", "ScopeOpened", None, "{}")
        .expect("event");
    store
        .seal_agent_scope(&first.id, "s2", "sealed", "final")
        .expect("seal first");

    let second = store
        .get_or_create_assistant_session("/projects/second")
        .expect("second session");
    store
        .open_agent_scope("s2", &second.id, 2, None, "plan", "Execution Scope")
        .expect("open second");
    let scope = store
        .get_agent_scope(&second.id, "s2")
        .expect("scope")
        .expect("row");
    assert_eq!(scope.session_id, second.id);
    assert_eq!(scope.mode, "plan");
    assert_eq!(scope.status, "open");
    assert!(scope.seal_reason.is_none());
    assert!(
        store
            .list_agent_events(&second.id, "s2", 0)
            .expect("events")
            .is_empty(),
        "a reused id must not inherit another session's events"
    );
    assert_eq!(
        store
            .list_agent_events(&first.id, "s2", 0)
            .expect("first session events")
            .len(),
        1,
        "another session must not clear the first session's events"
    );
    assert_eq!(
        store
            .get_agent_scope(&first.id, "s2")
            .expect("first scope")
            .expect("row")
            .session_id,
        first.id
    );
}

#[test]
fn schema_seventeen_agent_rows_migrate_into_session_scoped_keys() {
    let dir = TestDir::new("agent-scope-migrate");
    let path = dir.path().join("fnscope.db");
    {
        let connection = Connection::open(&path).expect("legacy db");
        connection
                .execute_batch(
                    r#"
                    CREATE TABLE assistant_sessions (
                        id TEXT PRIMARY KEY,
                        scope_id TEXT NOT NULL UNIQUE,
                        culture_notes TEXT NOT NULL DEFAULT '',
                        compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
                        token_ceiling INTEGER NOT NULL DEFAULT 200000,
                        focus_seq INTEGER NOT NULL DEFAULT 0,
                        created_at TEXT NOT NULL,
                        updated_at TEXT NOT NULL
                    );
                    CREATE TABLE agent_scopes (
                        id TEXT PRIMARY KEY,
                        session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        assistant_seq INTEGER NOT NULL,
                        parent_scope_id TEXT,
                        mode TEXT NOT NULL,
                        status TEXT NOT NULL,
                        title TEXT NOT NULL DEFAULT '',
                        opened_at TEXT NOT NULL,
                        sealed_at TEXT,
                        seal_reason TEXT
                    );
                    CREATE TABLE agent_events (
                        id TEXT PRIMARY KEY,
                        scope_id TEXT NOT NULL REFERENCES agent_scopes(id) ON DELETE CASCADE,
                        seq INTEGER NOT NULL,
                        kind TEXT NOT NULL,
                        call_id TEXT,
                        payload_json TEXT NOT NULL,
                        created_at TEXT NOT NULL,
                        UNIQUE(scope_id, seq)
                    );
                    CREATE TABLE agent_traces (
                        scope_id TEXT NOT NULL REFERENCES agent_scopes(id) ON DELETE CASCADE,
                        seq INTEGER NOT NULL,
                        stage TEXT NOT NULL,
                        message TEXT NOT NULL,
                        data_json TEXT,
                        created_at TEXT NOT NULL,
                        PRIMARY KEY (scope_id, seq)
                    );
                    INSERT INTO assistant_sessions
                        (id, scope_id, created_at, updated_at)
                    VALUES ('as_legacy', '/legacy/project', 't0', 't0');
                    INSERT INTO agent_scopes
                        (id, session_id, assistant_seq, mode, status, title, opened_at, seal_reason)
                    VALUES ('s2', 'as_legacy', 2, 'build', 'sealed', 'Execution Scope', 't1', 'final');
                    INSERT INTO agent_events
                        (id, scope_id, seq, kind, payload_json, created_at)
                    VALUES ('ae_1', 's2', 1, 'ScopeOpened', '{}', 't2');
                    INSERT INTO agent_traces
                        (scope_id, seq, stage, message, created_at)
                    VALUES ('s2', 1, 'turn.start', 'legacy', 't3');
                    "#,
                )
                .expect("seed legacy schema");
    }
    let store = Store::open(&path).expect("migrate legacy store");
    let scope = store
        .get_agent_scope("as_legacy", "s2")
        .expect("scope")
        .expect("row");
    assert_eq!(scope.seal_reason.as_deref(), Some("final"));
    let events = store
        .list_agent_events("as_legacy", "s2", 0)
        .expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "ScopeOpened");
    let traces = store
        .list_agent_traces("as_legacy", "s2", 0)
        .expect("traces");
    assert_eq!(traces.len(), 1);
    assert_eq!(traces[0].message, "legacy");

    // The rebuilt tables must keep per-session keys and foreign-key cascades live.
    let second = store
        .get_or_create_assistant_session("/another/project")
        .expect("second session");
    store
        .open_agent_scope("s2", &second.id, 2, None, "build", "Execution Scope")
        .expect("open second s2");
    store
        .append_agent_event(&second.id, "s2", "ScopeOpened", None, "{}")
        .expect("append second event");
    assert_eq!(
        store
            .list_agent_events("as_legacy", "s2", 0)
            .expect("legacy events")
            .len(),
        1,
        "a second session reusing s2 must not clear migrated rows"
    );
    assert!(store
        .append_agent_event("as_missing", "s2", "ScopeOpened", None, "{}")
        .is_err());
    {
        let connection = store.lock();
        connection
            .execute("DELETE FROM assistant_sessions WHERE id = ?1", [&second.id])
            .expect("delete second session");
    }
    assert!(store
        .list_agent_events(&second.id, "s2", 0)
        .expect("second events")
        .is_empty());
    assert_eq!(
        store
            .list_agent_events("as_legacy", "s2", 0)
            .expect("legacy events after delete")
            .len(),
        1
    );
}

#[test]
fn permission_rules_round_trip_per_session() {
    let dir = TestDir::new("agent-permission-rules");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = store
        .get_or_create_assistant_session("/projects/rules-a")
        .expect("first session");
    let second = store
        .get_or_create_assistant_session("/projects/rules-b")
        .expect("second session");
    store
        .add_agent_permission_rule(&first.id, "terminal.run", "pytest")
        .expect("first rule");
    store
        .add_agent_permission_rule(&first.id, "terminal.run", "cargo check")
        .expect("second rule");
    assert_eq!(
        store.list_agent_permission_rules(&first.id).expect("rules"),
        vec![
            ("terminal.run".to_owned(), "cargo check".to_owned()),
            ("terminal.run".to_owned(), "pytest".to_owned())
        ]
    );
    assert!(store
        .list_agent_permission_rules(&second.id)
        .expect("other rules")
        .is_empty());
    store
        .clear_agent_permission_rules(&first.id)
        .expect("clear");
    assert!(store
        .list_agent_permission_rules(&first.id)
        .expect("cleared")
        .is_empty());
}

#[test]
fn agent_scopes_and_events_are_removed_with_their_session() {
    let dir = TestDir::new("agent-scope-cascade");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/cascade")
        .expect("session");
    store
        .open_agent_scope("s4", &session.id, 4, None, "plan", "Execution Scope")
        .expect("open scope");
    store
        .append_agent_event(&session.id, "s4", "ScopeOpened", None, "{}")
        .expect("event");
    {
        let connection = store.lock();
        connection
            .execute(
                "DELETE FROM assistant_sessions WHERE id = ?1",
                [&session.id],
            )
            .expect("delete session");
    }
    assert!(store
        .get_agent_scope(&session.id, "s4")
        .expect("scope")
        .is_none());
    assert!(store
        .list_agent_events(&session.id, "s4", 0)
        .expect("events")
        .is_empty());
}

#[test]
fn engine_sessions_are_per_engine_overwritable_and_cascade_with_session() {
    let dir = TestDir::new("engine-sessions");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/engines")
        .expect("session");
    store
        .set_engine_session("opencode", &session.id, "ses_1", "/projects/engines")
        .expect("opencode binding");
    store
        .set_engine_session("codex", &session.id, "thread_1", "/projects/engines")
        .expect("codex binding");
    assert_eq!(
        store
            .engine_session_id("opencode", &session.id)
            .expect("read"),
        Some("ses_1".to_owned())
    );
    assert_eq!(
        store.engine_session_id("codex", &session.id).expect("read"),
        Some("thread_1".to_owned())
    );
    assert_eq!(
        store.opencode_session_id(&session.id).expect("legacy"),
        Some("ses_1".to_owned())
    );

    store
        .set_engine_session("opencode", &session.id, "ses_2", "/projects/engines")
        .expect("overwrite");
    let all = store.list_engine_sessions(&session.id).expect("list");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].engine_id, "codex");
    assert_eq!(all[1].external_session_id, "ses_2");
    assert_eq!(all[1].directory, "/projects/engines");
    assert!(store
        .set_engine_session("", &session.id, "x", "/projects/engines")
        .is_err());

    {
        let connection = store.lock();
        connection
            .execute(
                "DELETE FROM assistant_sessions WHERE id = ?1",
                [&session.id],
            )
            .expect("delete session");
    }
    assert!(store
        .list_engine_sessions(&session.id)
        .expect("after")
        .is_empty());
}

#[test]
fn assistant_status_update_keeps_content_and_actions() {
    let dir = TestDir::new("assistant-status");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/status")
        .expect("session");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");

    store
        .update_assistant_message(
            &session.id,
            placeholder.seq,
            "awaiting_confirmation",
            Some("Delete the schema."),
            Some(r#"[{"verb":"blueprint","action":"deleteSchema","args":{}}]"#),
        )
        .expect("update");

    let listed = store
        .list_assistant_messages(&session.id, 10)
        .expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, "awaiting_confirmation");
    assert_eq!(listed[0].content, "Delete the schema.");
    assert!(listed[0]
        .actions_json
        .as_deref()
        .is_some_and(|json| json.contains("deleteSchema")));
}

#[test]
fn assistant_message_meta_round_trips_and_defaults_for_older_rows() {
    let dir = TestDir::new("assistant-meta");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/meta")
        .expect("session");
    let plain = store
        .append_assistant_message(&session.id, "user", "hello", "complete", None, None)
        .expect("plain");
    assert_eq!(plain.model, None);
    assert_eq!(plain.usage_json, None);
    assert_eq!(plain.duration_ms, None);

    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    let usage = r#"{"inputTokens":469,"outputTokens":150,"reasoningTokens":496,"cachedTokens":23808,"totalTokens":24923}"#;
    store
        .set_assistant_message_meta(
            &session.id,
            placeholder.seq,
            Some("fnscope/deepseek-v4.1-flash"),
            Some(usage),
            Some(1152),
        )
        .expect("meta");

    let listed = store
        .list_assistant_messages(&session.id, 10)
        .expect("list");
    assert_eq!(
        listed[1].model.as_deref(),
        Some("fnscope/deepseek-v4.1-flash")
    );
    assert_eq!(listed[1].usage_json.as_deref(), Some(usage));
    assert_eq!(listed[1].duration_ms, Some(1152));
    assert_eq!(listed[0].model, None);

    let fetched = store
        .get_assistant_message(&session.id, placeholder.seq)
        .expect("get")
        .expect("row");
    assert_eq!(fetched.duration_ms, Some(1152));

    assert!(store
        .set_assistant_message_meta(&session.id, 99, None, None, None)
        .is_err());
}

#[test]
fn startup_marks_dangling_streaming_placeholders_interrupted() {
    let dir = TestDir::new("assistant-dangling-streaming");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/dangling")
        .expect("session");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    assert_eq!(
        store
            .interrupt_streaming_assistant_messages()
            .expect("interrupt"),
        1
    );
    let message = store
        .get_assistant_message(&session.id, placeholder.seq)
        .expect("read")
        .expect("message");
    assert_eq!(message.status, "interrupted");
    assert_eq!(
        store
            .interrupt_streaming_assistant_messages()
            .expect("second pass"),
        0
    );
}
