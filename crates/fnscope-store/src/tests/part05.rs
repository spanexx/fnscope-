use super::*;

#[test]
fn scanned_merge_protects_authored_schemas_byte_for_byte() {
    let (_dir, store, target) = project_with_store("merge-authored");
    let authored = match store
        .create_schema(&target, &sample_schema())
        .expect("create authored")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not duplicate"),
    };
    let before = serde_json::to_value(&authored).expect("serialize");

    let mut candidate = scanned_schema(
        "User",
        "src/models.ts",
        vec![
            scanned_field("id", "string", false),
            scanned_field("email", "text", true),
        ],
    );
    candidate.id = "sch_scanned_user".to_owned();
    let merge = store
        .upsert_scanned_schemas(
            &target,
            &[candidate],
            &[FunctionSchemaLink {
                fn_id: "src-api-findUser".to_owned(),
                schema_id: "sch_scanned_user".to_owned(),
                kind: "reads".to_owned(),
            }],
        )
        .expect("merge");
    assert_eq!(merge.protected, 1);
    assert_eq!(merge.created, 0);
    assert_eq!(merge.updated, 0);
    assert_eq!(merge.links, 1);
    let links = store.schema_links(&target).expect("links");
    assert_eq!(
        links[0].schema_id, authored.id,
        "links remap onto authored ids"
    );

    let after = store.get_schema(&target, &authored.id).expect("read");
    assert_eq!(
        serde_json::to_value(after).expect("serialize"),
        before,
        "authored schemas must stay byte-identical"
    );
    assert_eq!(
        store.list_schemas(&target).expect("list")[0].origin,
        "authored"
    );
}

#[test]
fn scanned_rescan_keeps_ids_and_constraints_then_drops_missing_fields() {
    let (_dir, store, target) = project_with_store("merge-scanned");
    let first = scanned_schema(
        "User",
        "src/models.ts",
        vec![
            scanned_field("id", "string", false),
            scanned_field("email", "string", true),
        ],
    );
    let merge = store
        .upsert_scanned_schemas(&target, &[first], &[])
        .expect("insert scanned");
    assert_eq!(merge.created, 1);

    let stored = store.list_schemas(&target).expect("list")[0].clone();
    let schema_id = stored.id.clone();
    let email_id = stored.fields[1].id.clone();
    assert_eq!(stored.origin, "scanned");
    assert_eq!(stored.source_file.as_deref(), Some("src/models.ts"));

    let rescan = scanned_schema(
        "User",
        "src/models.ts",
        vec![
            scanned_field("id", "uuid", false),
            scanned_field("email", "string", true),
            scanned_field("createdAt", "datetime", false),
        ],
    );
    let merge = store
        .upsert_scanned_schemas(&target, &[rescan], &[])
        .expect("rescan");
    assert_eq!(merge.updated, 1);
    assert_eq!(merge.created, 0);

    let stored = store.get_schema(&target, &schema_id).expect("get").unwrap();
    assert_eq!(stored.fields.len(), 3);
    assert_eq!(stored.fields[0].field_type, "uuid");
    assert_eq!(stored.fields[1].id, email_id, "matching field keeps its id");
    assert_eq!(
        stored.fields[1].constraints["unique"],
        serde_json::json!(true)
    );

    let rescan = scanned_schema(
        "User",
        "src/models.ts",
        vec![
            scanned_field("id", "uuid", false),
            scanned_field("createdAt", "datetime", false),
        ],
    );
    store
        .upsert_scanned_schemas(&target, &[rescan], &[])
        .expect("drop field");
    let stored = store.get_schema(&target, &schema_id).expect("get").unwrap();
    assert_eq!(stored.fields.len(), 2);
    assert!(stored.fields.iter().all(|field| field.name != "email"));
}

#[test]
fn scanned_relations_keep_ids_and_links_are_replaced_then_forgotten() {
    let (_dir, store, target) = project_with_store("merge-relations");
    let user = scanned_schema(
        "User",
        "src/models.ts",
        vec![
            scanned_field("id", "string", false),
            scanned_field("email", "string", true),
        ],
    );
    let mut wallet = scanned_schema(
        "Wallet",
        "src/models.ts",
        vec![
            scanned_field("id", "string", false),
            scanned_field("balance", "integer", false),
        ],
    );
    wallet.relations = vec![SchemaRelation {
        id: String::new(),
        kind: "belongsTo".to_owned(),
        target_schema_id: "sch_user".to_owned(),
        source_field: None,
        label: Some("owner".to_owned()),
    }];
    // Seed the target id explicitly so the relation resolves on the first merge.
    let mut user = user;
    user.id = "sch_user".to_owned();
    let merge = store
        .upsert_scanned_schemas(&target, &[user, wallet.clone()], &[])
        .expect("insert relations");
    assert_eq!(merge.created, 2);

    let stored = store
        .list_schemas(&target)
        .expect("list")
        .into_iter()
        .find(|schema| schema.name == "Wallet")
        .expect("wallet");
    let relation_id = stored.relations[0].id.clone();

    store
        .upsert_scanned_schemas(&target, &[wallet], &[])
        .expect("rescan relations");
    let stored = store
        .list_schemas(&target)
        .expect("list")
        .into_iter()
        .find(|schema| schema.name == "Wallet")
        .expect("wallet");
    assert_eq!(stored.relations[0].id, relation_id);
    assert_eq!(stored.relations[0].target_schema_id, "sch_user");

    let links = vec![
        FunctionSchemaLink {
            fn_id: "fn-find".to_owned(),
            schema_id: "sch_user".to_owned(),
            kind: "reads".to_owned(),
        },
        FunctionSchemaLink {
            fn_id: "fn-delete".to_owned(),
            schema_id: "sch_user".to_owned(),
            kind: "deletes".to_owned(),
        },
    ];
    let merge = store
        .upsert_scanned_schemas(&target, &[], &links)
        .expect("replace links");
    assert_eq!(merge.links, 2);
    assert_eq!(store.schema_links(&target).expect("links").len(), 2);

    let replaced = vec![FunctionSchemaLink {
        fn_id: "fn-find".to_owned(),
        schema_id: "sch_user".to_owned(),
        kind: "writes".to_owned(),
    }];
    store
        .upsert_scanned_schemas(&target, &[], &replaced)
        .expect("replace again");
    let links = store.schema_links(&target).expect("links");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].kind, "writes");

    assert!(store.forget(&target).expect("forget"));
    assert!(store.schema_links(&target).is_err(), "project is gone");
}

#[test]
fn assistant_seq_is_monotonic_and_independent_per_scope() {
    let dir = TestDir::new("assistant-seq");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = store
        .get_or_create_assistant_session("/projects/one")
        .expect("session one");
    let again = store
        .get_or_create_assistant_session("/projects/one")
        .expect("idempotent");
    assert_eq!(first.id, again.id);
    let other = store
        .get_or_create_assistant_session("/projects/two")
        .expect("session two");
    assert_ne!(first.id, other.id);

    let user = store
        .append_assistant_message(&first.id, "user", "first?", "complete", None, None)
        .expect("user");
    let reply = store
        .append_assistant_message(
            &first.id,
            "assistant",
            "",
            "streaming",
            None,
            Some(&user.id),
        )
        .expect("placeholder");
    let next = store
        .append_assistant_message(&first.id, "user", "second?", "complete", None, None)
        .expect("second user");
    assert_eq!((user.seq, reply.seq, next.seq), (1, 2, 3));
    assert_eq!(message_ref(3), "m3");

    let isolated = store
        .append_assistant_message(&other.id, "user", "elsewhere?", "complete", None, None)
        .expect("other user");
    assert_eq!(isolated.seq, 1, "seq restarts per scope");
    assert_eq!(isolated.session_id, other.id);
}

#[test]
fn agent_scope_and_event_rows_are_monotonic_and_seal_once() {
    let dir = TestDir::new("agent-scope-events");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/agent")
        .expect("session");
    let scope = store
        .open_agent_scope("s2", &session.id, 2, None, "build", "Execution Scope")
        .expect("open scope");
    assert_eq!(scope.status, "open");
    assert_eq!(scope.mode, "build");
    assert_eq!(scope.assistant_seq, 2);
    assert!(scope.parent_scope_id.is_none());
    assert!(scope.sealed_at.is_none());

    let first = store
        .append_agent_event(
            &session.id,
            "s2",
            "ScopeOpened",
            None,
            "{\"title\":\"Execution Scope\"}",
        )
        .expect("first event");
    let second = store
        .append_agent_event(
            &session.id,
            "s2",
            "ActionProposed",
            Some("call-1"),
            "{\"tool\":\"read_file\"}",
        )
        .expect("second event");
    assert_eq!((first.seq, second.seq), (1, 2));

    let all = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("list all");
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].kind, "ActionProposed");
    assert_eq!(all[1].call_id.as_deref(), Some("call-1"));
    let after_first = store
        .list_agent_events(&session.id, "s2", 1)
        .expect("list after");
    assert_eq!(after_first.len(), 1);
    assert_eq!(after_first[0].seq, 2);

    store
        .seal_agent_scope(&session.id, "s2", "sealed", "final")
        .expect("seal");
    let sealed = store
        .get_agent_scope(&session.id, "s2")
        .expect("read scope")
        .expect("scope exists");
    assert_eq!(sealed.status, "sealed");
    assert_eq!(sealed.seal_reason.as_deref(), Some("final"));
    assert!(sealed.sealed_at.is_some());
    // A second seal cannot rewrite the original reason.
    store
        .seal_agent_scope(&session.id, "s2", "sealed", "step_limit")
        .expect("idempotent seal");
    let again = store
        .get_agent_scope(&session.id, "s2")
        .expect("scope")
        .expect("row");
    assert_eq!(again.seal_reason.as_deref(), Some("final"));
}

#[test]
fn agent_trace_rows_are_monotonic_filtered_and_cascade_with_scope() {
    let dir = TestDir::new("agent-traces");
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("project dir");
    let project_key = canonical_root(&project).expect("canonical root");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session(&project_key)
        .expect("session");
    store
        .open_agent_scope("s2", &session.id, 2, None, "build", "Execution Scope")
        .expect("open scope");
    let first = store
        .append_agent_trace(&session.id, "s2", "turn.start", "runtime=opencode", None)
        .expect("first trace");
    let second = store
        .append_agent_trace(
            &session.id,
            "s2",
            "sidecar.spawn",
            "healthy",
            Some("{\"port\":1234}"),
        )
        .expect("second trace");
    assert_eq!((first.seq, second.seq), (1, 2));
    assert_eq!(second.data_json.as_deref(), Some("{\"port\":1234}"));

    let all = store
        .list_agent_traces(&session.id, "s2", 0)
        .expect("all traces");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].stage, "turn.start");
    assert_eq!(all[1].message, "healthy");
    let after = store
        .list_agent_traces(&session.id, "s2", 1)
        .expect("after first");
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].seq, 2);
    assert_eq!(
        store
            .list_agent_traces(&session.id, "other", 0)
            .expect("isolated"),
        Vec::new()
    );
    assert!(store
        .append_agent_trace(&session.id, "s2", "   ", "bad", None)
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
        .list_agent_traces(&session.id, "s2", 0)
        .expect("after forget")
        .is_empty());
}

#[test]
fn latest_agent_tasks_returns_the_newest_checklist_in_a_session() {
    let dir = TestDir::new("agent-latest-tasks");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/tasks")
        .expect("session");
    store
        .open_agent_scope("s2", &session.id, 2, None, "build", "Execution Scope")
        .expect("open scope");
    store
        .append_agent_event(
            &session.id,
            "s2",
            "TasksUpdated",
            None,
            "{\"tasks\":[{\"id\":\"t1\",\"title\":\"First\",\"status\":\"in_progress\"}]}",
        )
        .expect("first checklist");
    store
        .append_agent_event(
            &session.id,
            "s2",
            "TasksUpdated",
            None,
            "{\"tasks\":[{\"id\":\"t1\",\"title\":\"First\",\"status\":\"completed\"}]}",
        )
        .expect("second checklist");
    let latest = store
        .latest_agent_tasks(&session.id)
        .expect("latest tasks")
        .expect("a checklist");
    assert!(latest.contains("\"status\":\"completed\""));
    assert!(!latest.contains("in_progress"));
}
