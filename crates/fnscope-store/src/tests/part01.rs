use super::*;

#[test]
fn graph_round_trips_through_normalized_tables() {
    let dir = TestDir::new("round-trip");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let graph = sample_graph();

    let summary = store
        .upsert_graph(&target, "demo", "Demo", "A demo project", &graph)
        .expect("upsert");
    assert_eq!(summary.revision, 1);
    assert_eq!(summary.function_count, 1);
    assert_eq!(summary.file_count, 1);

    let loaded = store.load_graph(&target).expect("load").expect("present");
    assert_eq!(loaded, graph);
    assert_eq!(store.revision(&summary.root).expect("revision"), Some(1));

    let second = store
        .upsert_graph(&target, "demo", "Demo", "A demo project", &graph)
        .expect("second upsert");
    assert_eq!(second.revision, 1, "an identical rescan must not bump");
    assert_eq!(store.list_projects().expect("list").len(), 1);

    let mut changed = graph.clone();
    changed.functions[0].source_code.push_str(" // edited");
    let third = store
        .upsert_graph(&target, "demo", "Demo", "A demo project", &changed)
        .expect("third upsert");
    assert_eq!(third.revision, 2, "a real change must bump");
}

#[test]
fn schema_one_store_gains_the_class_name_column() {
    let dir = TestDir::new("migrate-class-name");
    let path = dir.path().join("fnscope.db");
    {
        let connection = Connection::open(&path).expect("open raw connection");
        connection
            .execute_batch(
                r#"
                    CREATE TABLE functions (
                        project_id INTEGER NOT NULL,
                        id TEXT NOT NULL,
                        position INTEGER NOT NULL,
                        name TEXT NOT NULL,
                        module TEXT NOT NULL,
                        file_path TEXT NOT NULL,
                        line INTEGER NOT NULL,
                        ast_hash TEXT NOT NULL,
                        version TEXT NOT NULL,
                        runtime TEXT NOT NULL,
                        purity TEXT NOT NULL,
                        timeout_ms INTEGER NOT NULL,
                        description TEXT NOT NULL,
                        source_code TEXT NOT NULL,
                        returns_type TEXT NOT NULL,
                        permissions_json TEXT NOT NULL,
                        tags_json TEXT NOT NULL,
                        PRIMARY KEY (project_id, id)
                    );
                    "#,
            )
            .expect("create schema-one functions table");
    }

    let store = Store::open(&path).expect("migrate the store");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let graph = sample_graph();
    store
        .upsert_graph(&target, "demo", "Demo", "", &graph)
        .expect("upsert after migration");
    let loaded = store.load_graph(&target).expect("load").expect("present");
    assert_eq!(
        loaded.functions[0].class_name.as_deref(),
        Some("Parser"),
        "the new column must survive insert and select"
    );
    assert_eq!(
        loaded.functions[0].parameters[0].input_id, "demo-parse:input:input",
        "the input id must survive insert and select"
    );
    assert_eq!(
        loaded.functions[0].steps[0].input_ids,
        vec!["demo-parse:input:input".to_owned()],
        "the step input links must survive insert and select"
    );
}

#[test]
fn cache_entries_are_shared_and_upserted() {
    let dir = TestDir::new("cache");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut cache = EnrichCache::default();
    cache.entries.insert(
        format!("sha256:{}", "b".repeat(64)),
        EnrichEntry {
            description: Some("Parses things.".to_owned()),
            step_titles: vec!["Read".to_owned()],
            step_details: vec!["Reads input.".to_owned()],
            defaults: BTreeMap::from([("input".to_owned(), serde_json::json!("hello"))]),
            tags: vec!["parser".to_owned()],
        },
    );
    store.save_enrich_cache(&cache).expect("save cache");
    assert_eq!(store.load_enrich_cache().expect("load cache"), cache);
}

#[test]
fn forget_removes_only_the_named_project() {
    let dir = TestDir::new("forget");
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir_all(&first).expect("first");
    fs::create_dir_all(&second).expect("second");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .upsert_graph(&first, "first", "", "", &sample_graph())
        .expect("first upsert");
    store
        .upsert_graph(&second, "second", "", "", &sample_graph())
        .expect("second upsert");

    assert!(store.forget(&first).expect("forget"));
    assert!(store.load_graph(&first).expect("load").is_none());
    assert!(store.load_graph(&second).expect("load").is_some());
    assert!(!store.forget(&first).expect("second forget"));
}

#[test]
fn create_project_makes_a_missing_directory_and_an_empty_graph() {
    let dir = TestDir::new("create-missing");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let target = dir.path().join("nested").join("deep").join("demo");

    let summary = store
        .create_project(&target, &sample_blueprint())
        .expect("create project");
    assert!(
        target.is_dir(),
        "the missing nested directory must be created"
    );
    assert_eq!(summary.function_count, 0);
    assert_eq!(summary.file_count, 0);
    assert_eq!(summary.label, "orders");
    assert!(
        !target.join(".agents").exists(),
        "an empty folder must not be scaffolded with hidden files"
    );

    let graph = store.load_graph(&target).expect("load").expect("present");
    assert!(graph.functions.is_empty());
    assert_eq!(graph.tool, "fnscope");
    assert_eq!(graph.schema_version, "1.0.0");

    let loaded = store
        .blueprint(&target)
        .expect("blueprint")
        .expect("present");
    assert_eq!(loaded, sample_blueprint());
}

#[test]
fn blueprint_round_trips_and_survives_a_rescan() {
    let dir = TestDir::new("blueprint-rescan");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");

    store
        .create_project(&target, &sample_blueprint())
        .expect("create");

    // A later scan replaces the graph but must never touch the blueprint.
    store
        .upsert_graph(&target, "project", "orders", "", &sample_graph())
        .expect("rescan");

    assert_eq!(
        store
            .blueprint(&target)
            .expect("blueprint")
            .expect("present"),
        sample_blueprint(),
        "the blueprint must survive a rescan"
    );
    let graph = store.load_graph(&target).expect("load").expect("present");
    assert_eq!(graph.functions.len(), 1);
}

#[test]
fn create_project_preserves_an_existing_scanned_graph() {
    let dir = TestDir::new("create-existing-graph");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");

    store
        .upsert_graph(&target, "project", "orders", "", &sample_graph())
        .expect("scan");
    let mut changed = sample_blueprint();
    changed.framework = Some("Actix".to_owned());
    store.create_project(&target, &changed).expect("create");

    let graph = store.load_graph(&target).expect("load").expect("present");
    assert_eq!(
        graph.functions.len(),
        1,
        "creating a blueprint must never erase an existing scan"
    );
    assert_eq!(
        store
            .blueprint(&target)
            .expect("blueprint")
            .expect("present")
            .framework
            .as_deref(),
        Some("Actix"),
        "the blueprint still updates"
    );
}

#[test]
fn forget_removes_child_rows_without_foreign_keys() {
    let dir = TestDir::new("forget-children");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .upsert_graph(&target, "project", "orders", "", &sample_graph())
        .expect("scan");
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
        "parameters",
        "steps",
        "callers",
        "errors",
        "return_fields",
        "blueprints",
        "functions",
    ] {
        let count: i64 = connection
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE project_id = ?1"),
                [project_id],
                |row| row.get(0),
            )
            .expect("count child rows");
        assert_eq!(count, 0, "{table} must not keep orphan rows");
    }
}

#[test]
fn schema_three_store_gains_the_blueprints_table() {
    let dir = TestDir::new("migrate-blueprints");
    let path = dir.path().join("fnscope.db");
    {
        let connection = Connection::open(&path).expect("open raw connection");
        connection
            .execute_batch(
                r#"
                    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO meta (key, value) VALUES ('schema_version', '3');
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
            .expect("create schema-three tables");
    }

    let store = Store::open(&path).expect("migrate the store");
    let connection = store.lock();
    for table in ["blueprints", "schemas", "schema_fields", "schema_relations"] {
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

    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    assert!(
        store.blueprint(&target).expect("blueprint").is_none(),
        "a migrated database has no blueprint rows"
    );
}

#[test]
fn forget_removes_the_blueprint_row() {
    let dir = TestDir::new("forget-blueprint");
    let target = dir.path().join("project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&target, &sample_blueprint())
        .expect("create");
    let created = store
        .create_schema(&target, &sample_schema())
        .expect("create schema");
    let schema = match created {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    assert!(store.blueprint(&target).expect("blueprint").is_some());
    assert_eq!(store.list_schemas(&target).expect("schemas").len(), 1);

    assert!(store.forget(&target).expect("forget"));
    assert!(
        store.blueprint(&target).expect("blueprint").is_none(),
        "forget must cascade to the blueprint row"
    );
    let connection = Connection::open(store.path()).expect("reopen store");
    for table in ["schemas", "schema_fields", "schema_relations"] {
        let count: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count schema child rows");
        assert_eq!(count, 0, "{table} must not keep rows after forget");
    }
    assert!(!schema.fields.is_empty(), "the fixture must have fields");
}
