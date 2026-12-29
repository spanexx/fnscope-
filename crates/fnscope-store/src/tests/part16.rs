use super::*;

#[test]
fn schema_29_migrates_v27_rows_to_main_and_allows_watcher_coexistence() {
    let dir = TestDir::new("schema-28-owner-migration");
    let path = dir.path().join("fnscope.db");
    {
        let connection = Connection::open(&path).expect("legacy db");
        connection
                .execute_batch(
                    r#"
                    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO meta (key, value) VALUES ('schema_version', '27');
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
                    CREATE TABLE assistant_messages (
                        id TEXT PRIMARY KEY,
                        session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        seq INTEGER NOT NULL,
                        role TEXT NOT NULL,
                        content TEXT NOT NULL,
                        status TEXT NOT NULL,
                        actions_json TEXT,
                        source_msg_id TEXT,
                        created_at TEXT NOT NULL,
                        reply_to_seq INTEGER,
                        reply_snippet TEXT,
                        model TEXT,
                        usage_json TEXT,
                        duration_ms INTEGER,
                        UNIQUE(session_id, seq)
                    );
                    CREATE TABLE agent_scopes (
                        session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        id TEXT NOT NULL,
                        assistant_seq INTEGER NOT NULL,
                        parent_scope_id TEXT,
                        mode TEXT NOT NULL,
                        status TEXT NOT NULL,
                        title TEXT NOT NULL DEFAULT '',
                        opened_at TEXT NOT NULL,
                        sealed_at TEXT,
                        seal_reason TEXT,
                        PRIMARY KEY (session_id, id)
                    );
                    CREATE TABLE engine_sessions (
                        engine_id TEXT NOT NULL,
                        assistant_session_id TEXT NOT NULL
                            REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        external_session_id TEXT NOT NULL,
                        directory TEXT NOT NULL,
                        created_at TEXT NOT NULL,
                        updated_at TEXT NOT NULL,
                        PRIMARY KEY (engine_id, assistant_session_id)
                    );
                    CREATE TABLE opencode_sessions (
                        assistant_session_id TEXT PRIMARY KEY
                            REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        opencode_session_id TEXT NOT NULL,
                        directory TEXT NOT NULL,
                        created_at TEXT NOT NULL,
                        updated_at TEXT NOT NULL
                    );
                    CREATE TABLE agent_permission_rules (
                        session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                        tool TEXT NOT NULL,
                        pattern TEXT NOT NULL,
                        created_at TEXT NOT NULL,
                        PRIMARY KEY (session_id, tool, pattern)
                    );
                    INSERT INTO assistant_sessions
                        (id, scope_id, culture_notes, compaction_mode, token_ceiling,
                         focus_seq, created_at, updated_at)
                    VALUES ('as_legacy', '/legacy/project', '{"directives":[]}', 'llm',
                            50000, 1, 't0', 't1');
                    INSERT INTO assistant_messages
                        (id, session_id, seq, role, content, status, created_at)
                    VALUES ('am_legacy', 'as_legacy', 1, 'user', 'legacy question', 'complete', 't2');
                    INSERT INTO agent_scopes
                        (session_id, id, assistant_seq, mode, status, title, opened_at, seal_reason)
                    VALUES ('as_legacy', 's1', 1, 'build', 'sealed', 'Legacy', 't3', 'final');
                    INSERT INTO engine_sessions
                        (engine_id, assistant_session_id, external_session_id, directory,
                         created_at, updated_at)
                    VALUES ('builtin', 'as_legacy', 'ext-main', '/legacy/project', 't4', 't4');
                    INSERT INTO opencode_sessions
                        (assistant_session_id, opencode_session_id, directory, created_at, updated_at)
                    VALUES ('as_legacy', 'opencode-legacy', '/legacy/project', 't5', 't5');
                    INSERT INTO agent_permission_rules (session_id, tool, pattern, created_at)
                    VALUES ('as_legacy', 'terminal.run', 'pytest', 't6');
                    "#,
                )
                .expect("seed v27 store");
    }

    let store = Store::open(&path).expect("migrate v27 store");
    assert_eq!(STORE_SCHEMA_VERSION, 32);
    let version: String = store
        .lock()
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .expect("read schema version");
    assert_eq!(version, STORE_SCHEMA_VERSION.to_string());

    let main = store
        .get_assistant_session("/legacy/project")
        .expect("read main")
        .expect("legacy row migrated");
    assert_eq!(main.id, "as_legacy");
    assert_eq!(main.owner_key, "main");
    assert_eq!(main.compaction_mode, "llm");
    assert_eq!(main.token_ceiling, 50_000);
    assert_eq!(main.focus_seq, 1);
    assert_eq!(main.culture_notes, "{\"directives\":[]}");
    assert_eq!(
        store
            .list_assistant_messages("as_legacy", 10)
            .expect("messages")
            .len(),
        1
    );
    let legacy_scope = store
        .get_agent_scope("as_legacy", "s1")
        .expect("scope")
        .expect("migrated scope");
    assert_eq!(legacy_scope.mode, "build");
    assert_eq!(legacy_scope.seal_reason.as_deref(), Some("final"));
    assert_eq!(
        store
            .list_engine_sessions("as_legacy")
            .expect("bindings")
            .len(),
        2
    );

    // A watcher session is a distinct row for the same canonical project.
    let watcher = store
        .get_or_create_assistant_session_for_owner("/legacy/project", "watcher:wat_a")
        .expect("watcher session");
    assert_ne!(watcher.id, main.id);
    assert_eq!(watcher.scope_id, "/legacy/project");
    assert_eq!(watcher.owner_key, "watcher:wat_a");
    assert_eq!(
        store
            .get_assistant_session_for_owner("/legacy/project", "  watcher:wat_a  ")
            .expect("trimmed lookup")
            .expect("watcher row")
            .id,
        watcher.id
    );
    assert_eq!(
        store
            .get_or_create_assistant_session_for_owner("/legacy/project", "watcher:wat_a")
            .expect("idempotent watcher")
            .id,
        watcher.id
    );
    assert_eq!(
        store
            .get_assistant_session("/legacy/project")
            .expect("main after watcher")
            .expect("main row")
            .id,
        main.id
    );

    store
        .append_assistant_message(&watcher.id, "user", "watcher note", "complete", None, None)
        .expect("watcher message");
    assert_eq!(
        store
            .list_assistant_messages(&main.id, 10)
            .expect("main messages")
            .len(),
        1,
        "watcher turns must not enter the human archive"
    );
    assert_eq!(
        store
            .list_assistant_messages(&watcher.id, 10)
            .expect("watcher messages")
            .len(),
        1
    );
    store
        .set_engine_session("builtin", &watcher.id, "ext-watcher", "/legacy/project")
        .expect("watcher binding");
    assert_eq!(
        store
            .engine_session_id("builtin", &main.id)
            .expect("main binding"),
        Some("ext-main".to_owned()),
        "engine bindings stay per assistant session, keyed by engine plus owner"
    );
    assert_eq!(
        store
            .engine_session_id("builtin", &watcher.id)
            .expect("watcher binding read"),
        Some("ext-watcher".to_owned())
    );
    assert_eq!(
        store
            .engine_session_id("opencode", &main.id)
            .expect("migrated opencode binding"),
        Some("opencode-legacy".to_owned())
    );

    assert!(store
        .get_assistant_session_for_owner("/legacy/project", "   ")
        .is_err());
    assert!(store
        .get_or_create_assistant_session_for_owner("/legacy/project", "")
        .is_err());

    // The rebuilt table keeps foreign-key cascades and rejects dangling children.
    assert!(store
        .append_assistant_message("as_missing", "user", "x", "complete", None, None)
        .is_err());
    assert!(store
        .delete_assistant_session_for_owner("/legacy/project", "watcher:wat_a")
        .expect("delete watcher"));
    assert!(!store
        .delete_assistant_session_for_owner("/legacy/project", "watcher:wat_a")
        .expect("delete watcher twice"));
    assert_eq!(
        store
            .list_assistant_messages(&watcher.id, 10)
            .expect("watcher messages gone")
            .len(),
        0
    );
    assert_eq!(
        store
            .list_engine_sessions(&watcher.id)
            .expect("watcher bindings gone")
            .len(),
        0
    );
    assert_eq!(
        store
            .list_engine_sessions(&main.id)
            .expect("main bindings intact")
            .len(),
        2
    );
}
