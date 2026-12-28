use super::*;

#[test]
fn annotations_keep_status_authorship_and_are_forgotten_with_the_project() {
    let (_dir, store, root) = project_with_store("annotations-crud");
    let annotation = store
        .create_annotation(
            &root,
            &Annotation {
                target_kind: "schema".to_owned(),
                target_id: "schema_room".to_owned(),
                target_name: Some("Room".to_owned()),
                title: "Add status enum".to_owned(),
                body: "Keep status constrained against the model.".to_owned(),
                ..Annotation::default()
            },
        )
        .expect("create annotation");
    assert_eq!(annotation.status, "open");
    assert_eq!(annotation.author, "user");
    assert!(store
        .create_annotation(
            &root,
            &Annotation {
                target_kind: "widget".to_owned(),
                target_id: "x".to_owned(),
                title: "Bad".to_owned(),
                body: "Bad".to_owned(),
                ..Annotation::default()
            }
        )
        .is_err());
    assert!(store
        .add_annotation_reply(&root, &annotation.id, "agent", "Add enum.", "note", None)
        .is_err());
    let reply = store
        .add_annotation_reply(
            &root,
            &annotation.id,
            "agent",
            "Add status enum values.",
            "planned",
            None,
        )
        .expect("planned reply");
    assert_eq!(reply.status, "planned");
    assert_eq!(store.annotation_counts(&root).unwrap().open, 1);
    let detail = store
        .annotation_detail(&root, &annotation.id)
        .expect("detail")
        .expect("found");
    assert_eq!(detail.replies.len(), 1);
    let updated = store
        .update_annotation(&root, &annotation.id, "Add status values", "Updated body")
        .expect("update")
        .expect("updated");
    assert_eq!(updated.title, "Add status values");
    let resolved = store
        .set_annotation_status(&root, &annotation.id, "resolved", Some("user"))
        .expect("resolve")
        .expect("resolved");
    assert_eq!(resolved.resolved_by.as_deref(), Some("user"));
    assert!(store
        .add_annotation_reply(&root, &annotation.id, "agent", "Late", "planned", None)
        .is_err());
    assert!(store
        .set_annotation_status(&root, &annotation.id, "resolved", Some("agent"))
        .is_err());
    let counts = store.annotation_counts(&root).unwrap();
    assert_eq!((counts.open, counts.resolved, counts.active), (0, 1, 0));
    let reopened = store
        .set_annotation_status(&root, &annotation.id, "open", None)
        .expect("reopen")
        .expect("reopened");
    assert_eq!(reopened.resolved_by, None);
    let working = store
        .set_annotation_status(&root, &annotation.id, "in_progress", None)
        .expect("in progress")
        .expect("working");
    assert_eq!(working.status, "in_progress");
    assert_eq!(store.annotation_counts(&root).unwrap().active, 1);
    let dismissed = store
        .set_annotation_status(&root, &annotation.id, "dismissed", None)
        .expect("dismiss")
        .expect("dismissed");
    assert_eq!(dismissed.status, "dismissed");
    let listed = store.list_annotations(&root, Some("all")).expect("list");
    assert_eq!(listed.len(), 1);
    assert!(store
        .list_annotations(&root, Some("active"))
        .expect("active")
        .is_empty());
    assert!(store.forget(&root).expect("forget"));
    let connection = store.lock();
    let remaining: i64 = connection
        .query_row("SELECT COUNT(*) FROM annotations", [], |row| row.get(0))
        .expect("count annotations");
    let replies: i64 = connection
        .query_row("SELECT COUNT(*) FROM annotation_replies", [], |row| {
            row.get(0)
        })
        .expect("count replies");
    assert_eq!((remaining, replies), (0, 0));
}

#[test]
fn agent_annotation_notes_move_only_their_own_active_status() {
    let (_dir, store, root) = project_with_store("agent-annotation-notes");
    let user = store
        .create_annotation(
            &root,
            &Annotation {
                target_kind: "schema".to_owned(),
                target_id: "schema_room".to_owned(),
                title: "User note".to_owned(),
                body: "Human-owned annotation.".to_owned(),
                ..Annotation::default()
            },
        )
        .expect("user annotation");
    let note = store
        .create_annotation_note(
            &root,
            &Annotation {
                target_kind: "function".to_owned(),
                target_id: "fn_1".to_owned(),
                target_name: Some("createRoom".to_owned()),
                title: "Add validation".to_owned(),
                body: "Validate the room name before insert.".to_owned(),
                author: "user".to_owned(),
                ..Annotation::default()
            },
        )
        .expect("agent note");
    assert_eq!(note.status, "open");
    assert_eq!(note.author, "agent", "creator path fixes authorship");
    assert_eq!(note.target_kind, "function");

    let working = store
        .set_annotation_status_by_agent(&root, &note.id, "in_progress")
        .expect("agent in progress")
        .expect("note exists");
    assert_eq!(working.status, "in_progress");
    let reopened = store
        .set_annotation_status_by_agent(&root, &note.id, " open ")
        .expect("agent reopen")
        .expect("note exists");
    assert_eq!(reopened.status, "open");
    assert_eq!(reopened.author, "agent");

    assert!(store
        .set_annotation_status_by_agent(&root, &note.id, "resolved")
        .is_err());
    assert!(store
        .set_annotation_status_by_agent(&root, &note.id, "dismissed")
        .is_err());
    assert!(store
        .set_annotation_status_by_agent(&root, &user.id, "in_progress")
        .is_err());
    assert!(store
        .set_annotation_status_by_agent(&root, "annotation_missing", "open")
        .expect("unknown returns none")
        .is_none());

    // A human-set stale status is outside the agent's open/in_progress lane.
    store
        .set_annotation_status(&root, &note.id, "stale", None)
        .expect("human stale");
    assert!(store
        .set_annotation_status_by_agent(&root, &note.id, "in_progress")
        .is_err());

    // Human/apply closure wins even on an agent-authored note.
    let resolved = store
        .set_annotation_status(&root, &note.id, "resolved", Some("user"))
        .expect("human resolve")
        .expect("note exists");
    assert_eq!(resolved.status, "resolved");
    assert!(store
        .set_annotation_status_by_agent(&root, &note.id, "in_progress")
        .is_err());
}

#[test]
fn change_blueprints_store_preview_patches_status_and_forget_cleanup() {
    let (_dir, store, root) = project_with_store("change-blueprints");
    let annotation = store
        .create_annotation(
            &root,
            &Annotation {
                target_kind: "schema".to_owned(),
                target_id: "schema_room".to_owned(),
                title: "Add status enum".to_owned(),
                body: "Constrain status values.".to_owned(),
                ..Annotation::default()
            },
        )
        .expect("annotation");
    let created = store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "Add status enum to Room".to_owned(),
                summary: "One targeted hunk".to_owned(),
                annotation_ids: vec![annotation.id.clone()],
                patches: vec![ChangePatch {
                    file_path: "src/room.ts".to_owned(),
                    base_hash: "fnv1a:base".to_owned(),
                    start_line: Some(4),
                    end_line: Some(4),
                    old_text: "status: string;".to_owned(),
                    replacement: "status: 'open' | 'ready';".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("create blueprint");
    assert!(created.id.starts_with("change_"));
    assert_eq!(created.status, "preview");
    assert_eq!(created.patches.len(), 1);
    assert_eq!(created.patches[0].status, "preview");
    assert_eq!(created.patches[0].base_hash, "fnv1a:base");
    assert_eq!(created.patches[0].start_line, Some(4));
    assert_eq!(created.annotation_ids, vec![annotation.id.clone()]);
    let counts = store.change_blueprint_counts(&root).unwrap();
    assert_eq!((counts.preview, counts.applied), (1, 0));
    let listed = store
        .list_change_blueprints(&root, Some("preview"))
        .expect("list preview");
    assert_eq!(listed.len(), 1);
    let applied = store
        .update_change_blueprint_status(&root, &created.id, "applied")
        .expect("apply")
        .expect("applied");
    assert_eq!(applied.status, "applied");
    assert!(applied.applied_at.is_some());
    assert_eq!(applied.patches[0].status, "applied");
    assert!(applied.patches[0].applied_at.is_some());
    let promoted = store
        .update_change_blueprint_status(&root, &created.id, "promoted")
        .expect("promote")
        .expect("promoted");
    assert_eq!(promoted.status, "promoted");
    assert!(promoted.promoted_at.is_some());
    store
        .link_annotation_change(&root, &annotation.id, &created.id)
        .expect("link");
    let resolved = store
        .set_annotation_status(&root, &annotation.id, "resolved", Some("apply"))
        .expect("resolve")
        .expect("resolved");
    assert_eq!(resolved.change_id.as_deref(), Some(created.id.as_str()));
    assert_eq!(resolved.resolved_by.as_deref(), Some("apply"));
    let rejected = store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "Rejected preview".to_owned(),
                patches: vec![ChangePatch {
                    file_path: "src/other.ts".to_owned(),
                    base_hash: "fnv1a:other".to_owned(),
                    old_text: "old".to_owned(),
                    replacement: "new".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("second preview");
    let rejected = store
        .update_change_blueprint_status(&root, &rejected.id, "rejected")
        .expect("reject")
        .expect("rejected");
    assert_eq!(rejected.status, "rejected");
    assert!(store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "No patches".to_owned(),
                ..ChangeBlueprint::default()
            }
        )
        .is_err());
    assert!(store.forget(&root).expect("forget"));
    let connection = store.lock();
    let blueprints: i64 = connection
        .query_row("SELECT COUNT(*) FROM change_blueprints", [], |row| {
            row.get(0)
        })
        .expect("count blueprints");
    let patches: i64 = connection
        .query_row("SELECT COUNT(*) FROM change_blueprint_patches", [], |row| {
            row.get(0)
        })
        .expect("count patches");
    assert_eq!((blueprints, patches), (0, 0));
}

#[test]
fn schema_26_has_the_change_ledger_tables_and_indexes() {
    let dir = TestDir::new("schema-26");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    assert!(STORE_SCHEMA_VERSION >= 26);
    let connection = store.lock();
    for table in ["graph_change_events", "graph_function_changes"] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count table");
        assert_eq!(count, 1, "{table} must exist");
    }
    for index in [
        "graph_change_events_project_revision",
        "graph_function_changes_project_revision",
        "graph_function_changes_event",
    ] {
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [index],
                |row| row.get(0),
            )
            .expect("count index");
        assert_eq!(count, 1, "{index} must exist");
    }
}

#[test]
fn graph_change_ledger_classifies_every_kind() {
    let dir = TestDir::new("change-kinds");
    let target = dir.path().join("project");
    fs::create_dir_all(&target).expect("create project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let before = change_graph(vec![
        change_fn("keep", "keep", "src/keep.rs", 'a', "fn keep() {}"),
        change_fn("mod", "mod", "src/mod.rs", 'b', "fn mod_fn() {\n one();\n}"),
        change_fn("gone", "gone", "src/gone.rs", 'c', "fn gone() {}"),
        change_fn("fmt", "fmt", "src/fmt.rs", 'd', "let x = 1;"),
        change_fn("move-old", "shared", "src/old.rs", 'e', "fn shared() {}"),
    ]);
    let first = store
        .upsert_graph_from(&target, "project", "Project", "", &before, "manual")
        .expect("first upsert");
    assert_eq!(first.added, 5);

    let mut keep = change_fn("keep", "keep", "src/keep.rs", 'a', "fn keep() {}");
    keep.line = 40;
    let after = change_graph(vec![
        keep,
        change_fn("mod", "mod", "src/mod.rs", 'f', "fn mod_fn() {\n two();\n}"),
        change_fn("fmt", "fmt", "src/fmt.rs", 'd', "let  x  =  1;"),
        change_fn("move-new", "shared", "src/new.rs", 'e', "fn shared() {}"),
        change_fn("add", "add", "src/add.rs", '7', "fn add() {}"),
    ]);
    let second = store
        .upsert_graph_from(&target, "project", "Project", "", &after, "watcher")
        .expect("second upsert");
    assert_eq!(
        (
            second.added,
            second.modified,
            second.removed,
            second.moved,
            second.formatted
        ),
        (1, 1, 1, 1, 1),
        "a line-only shift must not add a row"
    );
    assert!(!second.unchanged);
    assert_eq!(second.added_ids, vec!["add".to_owned()]);
    assert_eq!(second.modified_ids, vec!["mod".to_owned()]);
    assert_eq!(second.removed_ids, vec!["gone".to_owned()]);
    assert_eq!(second.moved_ids, vec!["move-new".to_owned()]);
    assert_eq!(second.formatted_ids, vec!["fmt".to_owned()]);
    assert_eq!(
        second.changed_paths,
        vec![
            "src/add.rs".to_owned(),
            "src/fmt.rs".to_owned(),
            "src/gone.rs".to_owned(),
            "src/mod.rs".to_owned(),
            "src/new.rs".to_owned(),
        ]
    );
}
