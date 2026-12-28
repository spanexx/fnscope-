use super::*;

#[test]
fn schema_thirteen_migrates_edge_targets_and_relation_source_fields() {
    let dir = TestDir::new("draft-target-migrate");
    let path = dir.path().join("fnscope.db");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    {
        let store = Store::open(&path).expect("open store");
        store
            .create_project(
                &target,
                &fnscope_model::ProjectBlueprint {
                    name: "migrate".to_owned(),
                    language: "TypeScript".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        let schema = SchemaRecord {
            id: "sch_order".to_owned(),
            name: "Order".to_owned(),
            description: None,
            fields: Vec::new(),
            relations: Vec::new(),
            origin: "authored".to_owned(),
            source_file: None,
        };
        store.create_schema(&target, &schema).expect("schema");
        let draft = DraftFnRecord {
            id: "dfn_checkout".to_owned(),
            kind: "controller".to_owned(),
            name: "checkout".to_owned(),
            module: None,
            description: None,
            inputs: Vec::new(),
            steps: Vec::new(),
            returns: String::new(),
            errors: Vec::new(),
            edges: vec![FnSchemaEdge {
                id: "fse_order".to_owned(),
                fn_id: "dfn_checkout".to_owned(),
                target_kind: "schema".to_owned(),
                target_id: "sch_order".to_owned(),
                kind: "mutates".to_owned(),
                label: None,
            }],
        };
        store.create_draft(&target, &draft).expect("draft");
        let connection = store.lock();
        connection
            .execute("ALTER TABLE schema_relations DROP COLUMN source_field", [])
            .expect("drop source_field");
        connection
            .execute("ALTER TABLE fn_schema_edges DROP COLUMN target_kind", [])
            .expect("drop target_kind");
        connection
            .execute("ALTER TABLE fn_schema_edges DROP COLUMN target_id", [])
            .expect("drop target_id");
        connection
            .execute(
                "UPDATE meta SET value = '13' WHERE key = 'schema_version'",
                [],
            )
            .expect("rewind version");
    }
    let store = Store::open(&path).expect("migrate store");
    let connection = store.lock();
    let columns: Vec<String> = connection
        .prepare("PRAGMA table_info(fn_schema_edges)")
        .expect("prepare")
        .query_map([], |row| row.get::<_, String>(1))
        .expect("columns")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("read columns");
    assert!(columns.iter().any(|name| name == "target_kind"));
    assert!(columns.iter().any(|name| name == "target_id"));
    let relation_columns: Vec<String> = connection
        .prepare("PRAGMA table_info(schema_relations)")
        .expect("prepare")
        .query_map([], |row| row.get::<_, String>(1))
        .expect("columns")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("read columns");
    assert!(relation_columns.iter().any(|name| name == "source_field"));
    let version: String = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .expect("version");
    assert_eq!(version, STORE_SCHEMA_VERSION.to_string());
    drop(connection);
    let loaded = store
        .get_draft(&target, "dfn_checkout")
        .expect("draft")
        .expect("stored");
    assert_eq!(loaded.edges[0].target_kind, "schema");
    assert_eq!(loaded.edges[0].target_id, "sch_order");
}

#[test]
fn schema_four_store_gains_the_schema_tables_and_keeps_blueprints() {
    let dir = TestDir::new("migrate-schemas");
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
                    INSERT INTO meta (key, value) VALUES ('schema_version', '4');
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
                    CREATE TABLE blueprints (
                        project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                        name TEXT NOT NULL,
                        language TEXT NOT NULL,
                        framework TEXT,
                        database TEXT,
                        notes TEXT,
                        updated_at TEXT NOT NULL
                    );
                    "#,
            )
            .expect("create schema-four tables");
        connection
            .execute(
                "INSERT INTO projects
                     (root, display_root, label, note, tool, schema_version, generated_at,
                      function_count, file_count, revision, updated_at)
                     VALUES (?1, 'project', 'orders', '', 'fnscope', '1.0.0',
                             '2026-12-08T00:00:00Z', 0, 0, 1, '2026-12-08T00:00:00Z')",
                [&root],
            )
            .expect("insert project");
        connection
            .execute(
                "INSERT INTO blueprints (project_id, name, language, updated_at)
                     VALUES (1, 'orders', 'Rust', '2026-12-08T00:00:00Z')",
                [],
            )
            .expect("insert blueprint");
    }

    let store = Store::open(&path).expect("migrate the store");
    let connection = store.lock();
    for table in ["schemas", "schema_fields", "schema_relations"] {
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

    let blueprint = store
        .blueprint(&target)
        .expect("read migrated blueprint")
        .expect("blueprint must survive");
    assert_eq!(blueprint.name, "orders");
    assert!(store.list_schemas(&target).expect("schemas").is_empty());
}

#[test]
fn schemas_survive_a_graph_rescan() {
    let (_dir, store, target) = project_with_store("schema-rescan");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create user")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    store
        .upsert_graph(&target, "project", "", "", &sample_graph())
        .expect("rescan");
    let listed = store.list_schemas(&target).expect("list after rescan");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, user.id);
    assert_eq!(listed[0].fields.len(), 2);
    assert_eq!(
        store
            .load_graph(&target)
            .expect("graph")
            .map(|g| g.functions.len()),
        Some(1)
    );
}

#[test]
fn active_server_round_trips_and_removes() {
    let dir = TestDir::new("active-server");
    let path = dir.path().join("server.json");
    let server = ActiveServer {
        port: 4310,
        pid: 42,
        db: Some(dir.path().join("fnscope.db")),
    };

    write_active_server(&path, &server).expect("write");
    assert_eq!(
        read_active_server(&path).expect("read"),
        Some(server.clone()),
        "the record must round-trip"
    );

    remove_active_server(&path).expect("remove");
    assert!(
        read_active_server(&path).expect("read").is_none(),
        "a removed record must read as None"
    );
    remove_active_server(&path).expect("remove again is Ok");
}

#[test]
fn draft_crud_preserves_order_ids_and_replaces_children() {
    let (_dir, store, target) = project_with_store("draft-crud");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let first = match store
        .create_draft(&target, &sample_draft(&user.id))
        .expect("create draft")
    {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    assert!(first.id.starts_with("dfn_"));
    assert!(first.inputs[0].id.starts_with("inp_"));
    assert!(first.steps[0].id.starts_with("stp_"));
    assert!(first.edges[0].id.starts_with("fse_"));
    assert_eq!(
        first.edges[0].fn_id, first.id,
        "create must stamp the edge owner"
    );

    let mut second = sample_draft(&user.id);
    second.name = "GET /orders".to_owned();
    second.edges.clear();
    let second = match store.create_draft(&target, &second).expect("second draft") {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("second create must not be a duplicate"),
    };

    let listed = store.list_drafts(&target).expect("list");
    assert_eq!(
        listed
            .iter()
            .map(|draft| draft.name.as_str())
            .collect::<Vec<_>>(),
        vec!["POST /checkout", "GET /orders"]
    );
    assert_eq!(
        store.get_draft(&target, &first.id).expect("get"),
        Some(first.clone())
    );

    let duplicate = store
        .create_draft(&target, &first)
        .expect("duplicate create");
    assert_eq!(duplicate, CreateDraftOutcome::Duplicate);

    // Keep the draft id and first input id, drop the step, add an input.
    let input_id = first.inputs[0].id.clone();
    let mut updated = first.clone();
    updated.name = "POST /checkout v2".to_owned();
    updated.steps.clear();
    updated.inputs.push(DraftFnInput {
        id: String::new(),
        name: "currency".to_owned(),
        field_type: "string".to_owned(),
        required: false,
        default: Some("USD".to_owned()),
    });
    let updated = store.upsert_draft(&target, &updated).expect("update");
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.inputs[0].id, input_id, "supplied ids are preserved");
    assert!(updated.inputs[1].id.starts_with("inp_"));
    assert!(updated.steps.is_empty(), "omitted children are removed");

    let listed = store.list_drafts(&target).expect("list after update");
    assert_eq!(
        listed[0].name, "POST /checkout v2",
        "an update keeps creation position"
    );
    assert_eq!(listed[1].id, second.id);
    let second_id = second.id.clone();
    assert_eq!(
        store.delete_draft(&target, &second_id).expect("delete"),
        DeleteDraftOutcome::Deleted(second)
    );
    assert_eq!(
        store
            .delete_draft(&target, &second_id)
            .expect("delete again"),
        DeleteDraftOutcome::NotFound
    );
}

#[test]
fn draft_rejects_an_unknown_edge_target() {
    let (_dir, store, target) = project_with_store("draft-target");
    let error = store
        .create_draft(&target, &sample_draft("sch_absent"))
        .expect_err("unknown edge target must be rejected");
    assert!(error.to_string().contains("unknown schema"));
    assert!(store.list_drafts(&target).expect("list").is_empty());
}

#[test]
fn draft_edge_blocks_schema_delete_with_edge_ids() {
    let (_dir, store, target) = project_with_store("draft-delete");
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
    let edge_id = draft.edges[0].id.clone();

    match store
        .delete_schema(&target, &user.id)
        .expect("blocked delete")
    {
        DeleteSchemaOutcome::Referenced { schemas, drafts } => {
            assert!(schemas.is_empty(), "no schema relation targets it");
            assert_eq!(drafts.len(), 1);
            assert_eq!(drafts[0].fn_id, draft.id);
            assert_eq!(drafts[0].name, draft.name);
            assert_eq!(drafts[0].edge_ids, vec![edge_id]);
        }
        other => panic!("expected Referenced, got {other:?}"),
    }
    assert_eq!(
        store.get_schema(&target, &user.id).expect("get"),
        Some(user.clone()),
        "a blocked delete must not remove the schema"
    );

    store
        .delete_draft(&target, &draft.id)
        .expect("delete draft");
    assert!(matches!(
        store
            .delete_schema(&target, &user.id)
            .expect("delete schema"),
        DeleteSchemaOutcome::Deleted(_)
    ));
}
