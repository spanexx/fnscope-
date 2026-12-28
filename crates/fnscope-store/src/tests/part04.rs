use super::*;

#[test]
fn drafts_survive_a_graph_rescan() {
    let (_dir, store, target) = project_with_store("draft-rescan");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let draft = match store
        .create_draft(&target, &sample_draft(&user.id))
        .expect("create draft")
    {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    store
        .upsert_graph(&target, "project", "", "", &sample_graph())
        .expect("rescan");
    assert_eq!(
        store.list_drafts(&target).expect("list after rescan"),
        vec![draft],
        "a re-scan must not touch the draft tables"
    );
    assert_eq!(
        store
            .load_graph(&target)
            .expect("graph")
            .map(|graph| graph.functions.len()),
        Some(1)
    );
}

#[test]
fn schema_five_store_gains_the_draft_tables_and_keeps_schemas() {
    let dir = TestDir::new("migrate-drafts");
    let path = dir.path().join("fnscope.db");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let root = canonical_root(&target).expect("canonical root");
    {
        let connection = Connection::open(&path).expect("open raw connection");
        connection
            .execute_batch(
                r#"
                    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO meta (key, value) VALUES ('schema_version', '5');
                    CREATE TABLE projects (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        root TEXT NOT NULL UNIQUE,
                        display_root TEXT NOT NULL,
                        label TEXT NOT NULL DEFAULT '',
                        note TEXT NOT NULL DEFAULT '',
                        tool TEXT NOT NULL,
                        schema_version TEXT NOT NULL,
                        generated_at TEXT NOT NULL,
                        function_count INTEGER NOT NULL,
                        file_count INTEGER NOT NULL,
                        revision INTEGER NOT NULL DEFAULT 1,
                        updated_at TEXT NOT NULL
                    );
                    CREATE TABLE schemas (
                        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                        id TEXT NOT NULL,
                        position INTEGER NOT NULL,
                        name TEXT NOT NULL,
                        description TEXT,
                        updated_at TEXT NOT NULL,
                        PRIMARY KEY (project_id, id)
                    );
                    CREATE TABLE schema_fields (
                        project_id INTEGER NOT NULL,
                        schema_id TEXT NOT NULL,
                        id TEXT NOT NULL,
                        position INTEGER NOT NULL,
                        name TEXT NOT NULL,
                        field_type TEXT NOT NULL,
                        required INTEGER NOT NULL,
                        constraints_json TEXT NOT NULL DEFAULT '{}',
                        PRIMARY KEY (project_id, schema_id, id)
                    );
                    CREATE TABLE schema_relations (
                        project_id INTEGER NOT NULL,
                        schema_id TEXT NOT NULL,
                        id TEXT NOT NULL,
                        position INTEGER NOT NULL,
                        kind TEXT NOT NULL,
                        target_schema_id TEXT NOT NULL,
                        label TEXT,
                        PRIMARY KEY (project_id, schema_id, id)
                    );
                    "#,
            )
            .expect("create schema-five tables");
        connection
            .execute(
                "INSERT INTO projects
                     (root, display_root, label, note, tool, schema_version, generated_at,
                      function_count, file_count, revision, updated_at)
                     VALUES (?1, 'project', 'orders', '', 'fnscope', '1.0.0',
                             '2026-12-09T00:00:00Z', 0, 0, 1, '2026-12-09T00:00:00Z')",
                [&root],
            )
            .expect("insert project");
        connection
            .execute(
                "INSERT INTO schemas (project_id, id, position, name, description, updated_at)
                     VALUES (1, 'sch_user', 0, 'User', NULL, '2026-12-09T00:00:00Z')",
                [],
            )
            .expect("insert schema");
    }

    let store = Store::open(&path).expect("migrate the store");
    let connection = store.lock();
    for table in [
        "draft_functions",
        "draft_fn_inputs",
        "draft_fn_steps",
        "fn_schema_edges",
    ] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                     WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count migrated table");
        assert_eq!(count, 1, "migration must add the {table} table");
    }
    let version: String = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .expect("read schema version");
    assert_eq!(
        version,
        STORE_SCHEMA_VERSION.to_string(),
        "the schema version must track the latest migration"
    );
    drop(connection);

    let schemas = store.list_schemas(&target).expect("schemas");
    assert_eq!(schemas.len(), 1, "a schema-five schema must survive");
    assert_eq!(schemas[0].id, "sch_user");
    assert!(store.list_drafts(&target).expect("drafts").is_empty());
}

#[test]
fn schema_seven_store_gains_the_assistant_tables_and_keeps_projects() {
    let dir = TestDir::new("migrate-assistant");
    let path = dir.path().join("fnscope.db");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let root = canonical_root(&target).expect("canonical root");
    {
        let connection = Connection::open(&path).expect("open raw connection");
        connection
            .execute_batch(
                r#"
                    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO meta (key, value) VALUES ('schema_version', '7');
                    CREATE TABLE projects (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        root TEXT NOT NULL UNIQUE,
                        display_root TEXT NOT NULL,
                        label TEXT NOT NULL DEFAULT '',
                        note TEXT NOT NULL DEFAULT '',
                        tool TEXT NOT NULL,
                        schema_version TEXT NOT NULL,
                        generated_at TEXT NOT NULL,
                        function_count INTEGER NOT NULL,
                        file_count INTEGER NOT NULL,
                        revision INTEGER NOT NULL DEFAULT 1,
                        updated_at TEXT NOT NULL
                    );
                    "#,
            )
            .expect("create schema-seven tables");
        connection
            .execute(
                "INSERT INTO projects
                     (root, display_root, label, note, tool, schema_version, generated_at,
                      function_count, file_count, revision, updated_at)
                     VALUES (?1, 'project', 'orders', '', 'fnscope', '1.0.0',
                             '2026-12-09T00:00:00Z', 0, 0, 1, '2026-12-09T00:00:00Z')",
                [&root],
            )
            .expect("insert project");
    }

    let store = Store::open(&path).expect("migrate the store");
    let connection = store.lock();
    for table in [
        "assistant_sessions",
        "assistant_messages",
        "agent_scopes",
        "agent_events",
        "agent_traces",
        "engine_sessions",
    ] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                     WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count migrated table");
        assert_eq!(count, 1, "migration must add the {table} table");
    }
    let index: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND name = 'assistant_messages_session_seq'",
            [],
            |row| row.get(0),
        )
        .expect("count migrated index");
    assert_eq!(index, 1, "migration must add the session/seq index");
    let version: String = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .expect("read schema version");
    assert_eq!(
        version,
        STORE_SCHEMA_VERSION.to_string(),
        "the schema version must track the latest migration"
    );
    drop(connection);

    assert_eq!(
        store.list_projects().expect("projects").len(),
        1,
        "an existing project row must survive"
    );
    let session = store
        .get_or_create_assistant_session(&root)
        .expect("assistant session on a migrated store");
    assert_eq!(session.token_ceiling, 200_000);
    assert_eq!(session.compaction_mode, "deterministic");
    assert!(store
        .list_assistant_messages(&session.id, 10)
        .expect("empty archive")
        .is_empty());
}

#[test]
fn forget_removes_every_draft_table_row() {
    let (dir, store, target) = project_with_store("forget-drafts");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    store
        .create_draft(&target, &sample_draft(&user.id))
        .expect("create draft");
    let key = canonical_root(&target).expect("canonical root");
    let project_id: i64 = {
        let connection = store.lock();
        connection
            .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                row.get(0)
            })
            .expect("project id")
    };

    assert!(store.forget(&target).expect("forget"));

    let connection = Connection::open(store.path()).expect("reopen store");
    for table in [
        "draft_functions",
        "draft_fn_inputs",
        "draft_fn_steps",
        "fn_schema_edges",
    ] {
        let count: i64 = connection
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE project_id = ?1"),
                [project_id],
                |row| row.get(0),
            )
            .expect("count draft rows");
        assert_eq!(count, 0, "{table} must not keep orphan rows");
    }
    drop(connection);
    drop(dir);
}

#[test]
fn active_server_path_sits_beside_the_database() {
    let dir = TestDir::new("active-server-path");
    let db = dir.path().join("fnscope.db");

    let explicit = active_server_path(Some(&db));
    assert_eq!(explicit, dir.path().join("fnscope.db.server.json"));
    assert_eq!(
        explicit.file_name().and_then(|n| n.to_str()),
        Some("fnscope.db.server.json"),
        "a custom database gets its own marker"
    );

    // The default path keeps the plain server.json name.
    let default = active_server_path(None);
    let default_db = default_path();
    assert_eq!(
        default.file_name().and_then(|n| n.to_str()),
        Some("server.json")
    );
    assert_eq!(default.parent(), default_db.parent());
    assert_eq!(active_server_path(Some(&default_db)), default);

    // A database literally named server.json never collides with the marker.
    let collision = active_server_path(Some(Path::new("server.json")));
    assert_eq!(
        collision.file_name().and_then(|name| name.to_str()),
        Some("server.json.server.json")
    );
}

#[test]
fn blueprint_snapshot_returns_blueprint_schemas_and_drafts_in_order() {
    let (_dir, store, target) = project_with_store("blueprint-snapshot");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create user")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let mut wallet = sample_schema();
    wallet.name = "Wallet".to_owned();
    wallet.fields[0].name = "balance".to_owned();
    wallet.fields[0].field_type = "float".to_owned();
    wallet.relations.clear();
    assert!(matches!(
        store
            .create_schema(&target, &wallet)
            .expect("create wallet"),
        CreateSchemaOutcome::Created(_)
    ));

    let mut first = sample_draft(&user.id);
    first.name = "POST /first".to_owned();
    let first = match store.create_draft(&target, &first).expect("create first") {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("first draft must not be a duplicate"),
    };
    let mut second = sample_draft(&user.id);
    second.name = "POST /second".to_owned();
    let second = match store.create_draft(&target, &second).expect("create second") {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("second draft must not be a duplicate"),
    };

    let snapshot = store.blueprint_snapshot(&target).expect("snapshot");
    assert_eq!(snapshot.blueprint, Some(sample_blueprint()));
    assert_eq!(
        snapshot
            .schemas
            .iter()
            .map(|schema| schema.name.as_str())
            .collect::<Vec<_>>(),
        vec!["User", "Wallet"],
        "schemas must keep creation order"
    );
    assert_eq!(
        snapshot
            .drafts
            .iter()
            .map(|draft| draft.id.as_str())
            .collect::<Vec<_>>(),
        vec![first.id.as_str(), second.id.as_str()],
        "drafts must keep creation order"
    );
    assert_eq!(snapshot.drafts[0].steps.len(), 1);
    assert_eq!(snapshot.drafts[0].edges[0].fn_id, first.id);
}

#[test]
fn blueprint_snapshot_of_an_empty_project_has_no_schemas_or_drafts() {
    let (_dir, store, target) = project_with_store("blueprint-snapshot-empty");

    let snapshot = store.blueprint_snapshot(&target).expect("snapshot");
    assert_eq!(snapshot.blueprint, Some(sample_blueprint()));
    assert!(snapshot.schemas.is_empty());
    assert!(snapshot.drafts.is_empty());
}
