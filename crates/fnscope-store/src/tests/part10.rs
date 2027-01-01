use super::*;

#[test]
fn plans_validate_patch_references_and_feed_goal_context() {
    let (_dir, store, root) = project_with_store("goal-plan");
    let goal = store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "import",
        )
        .expect("goal");
    let schema = match store
        .create_schema(&root, &sample_schema())
        .expect("schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("duplicate schema"),
    };

    let bad = store.save_plan(
        &root,
        &PlanRecord {
            title: "Broken".to_owned(),
            patches: vec![PlanPatch {
                title: "Ghost".to_owned(),
                schema_ids: vec!["schema_missing".to_owned()],
                ..PlanPatch::default()
            }],
            ..PlanRecord::default()
        },
    );
    assert!(bad.is_err(), "unknown schemas must be rejected");

    let bad_dependency = store.save_plan(
        &root,
        &PlanRecord {
            title: "Broken dependency".to_owned(),
            patches: vec![PlanPatch {
                id: "patch_first".to_owned(),
                title: "First".to_owned(),
                depends_on: vec!["patch_missing".to_owned()],
                ..PlanPatch::default()
            }],
            ..PlanRecord::default()
        },
    );
    assert!(bad_dependency.is_err());

    let saved = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Reservations plan".to_owned(),
                summary: "Schema first, then flow".to_owned(),
                patches: vec![
                    PlanPatch {
                        id: "patch_schema".to_owned(),
                        title: "Add reservation schema".to_owned(),
                        summary: "dates, guest and room".to_owned(),
                        schema_ids: vec![schema.id.clone()],
                        ..PlanPatch::default()
                    },
                    PlanPatch {
                        id: "patch_flow".to_owned(),
                        title: "Draft create reservation".to_owned(),
                        summary: "validate then insert".to_owned(),
                        depends_on: vec!["patch_schema".to_owned()],
                        ..PlanPatch::default()
                    },
                ],
                ..PlanRecord::default()
            },
        )
        .expect("save plan");
    assert_eq!(saved.goal_id, goal.id);
    assert_eq!(saved.goal_revision, 1);
    assert_eq!(saved.skill_id, "feature-pipeline");
    assert_eq!(saved.patches.len(), 2);
    assert_eq!(saved.patches[0].status, "planned");
    assert_eq!(store.list_plans(&root).expect("list").len(), 1);
    assert_eq!(
        store
            .plans_for_goal(&root, &goal.id)
            .expect("goal plans")
            .len(),
        1
    );

    let context = store.goal_context(&root).expect("context");
    assert_eq!(
        context.goal.as_ref().map(|g| g.id.as_str()),
        Some(goal.id.as_str())
    );
    assert_eq!(
        context.plan.as_ref().map(|plan| plan.id.as_str()),
        Some(saved.id.as_str())
    );
    assert_eq!(
        context.plan.as_ref().unwrap().patches[1].depends_on,
        vec!["patch_schema"]
    );

    // Replacing keeps one plan id but swaps the patch list.
    let replaced = store
        .save_plan(
            &root,
            &PlanRecord {
                id: saved.id.clone(),
                title: "Reservations plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "patch_only".to_owned(),
                    title: "Only patch".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("replace");
    assert_eq!(replaced.id, saved.id);
    assert_eq!(replaced.patches.len(), 1);

    // Deleting the goal removes its plans and clears the active pointer.
    assert!(store.delete_goal(&root, &goal.id).expect("delete goal"));
    assert!(store.list_plans(&root).expect("plans").is_empty());
    assert!(store
        .goal_state(&root)
        .expect("state")
        .active_goal_id
        .is_none());
    assert!(store.get_goal(&root, &goal.id).expect("get").is_none());
}

#[test]
fn forget_removes_goal_skill_and_plan_rows() {
    let (_dir, store, root) = project_with_store("goal-forget");
    let goal = store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "import",
        )
        .expect("goal");
    let skill = store
        .create_skill(&root, "Mine", "", "My planning method")
        .expect("skill");
    store
        .set_goal_state(&root, Some(&goal.id), Some(&skill.id))
        .expect("state");
    store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Plan".to_owned(),
                patches: vec![PlanPatch {
                    title: "First patch".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("plan");
    assert!(store.forget(&root).expect("forget"));
    let connection = store.lock();
    for table in [
        "goals",
        "goal_revisions",
        "skills",
        "plans",
        "plan_patches",
        "project_goal_state",
    ] {
        let count: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 0, "{table} must be empty after forget");
    }
}

#[test]
fn active_goal_is_materialized_at_agent_goal_file_and_cleared_without_one() {
    let (_dir, store, root) = project_with_store("goal-file");
    let file = root.join(".agents").join("goals").join("GOAL.md");
    assert!(!file.exists());
    let first = store
        .create_goal(
            &root,
            "Book rooms",
            "# Book rooms\n\nLet guests reserve rooms",
            vec!["No overbooking".to_owned()],
            "imported",
        )
        .expect("goal");
    let created = fs::read_to_string(&file).expect("goal file");
    assert_eq!(
        created,
        "# Book rooms\n\nLet guests reserve rooms\n\n## Constraints\n- No overbooking\n"
    );

    store
        .update_goal(
            &root,
            &first.id,
            "Book rooms",
            "Let guests reserve and cancel",
            Vec::new(),
            "user",
            "edit",
        )
        .expect("update")
        .expect("goal");
    let updated = fs::read_to_string(&file).expect("updated file");
    assert!(updated.contains("reserve and cancel"));
    assert!(!updated.contains("## Constraints"));

    store
        .propose_goal_edit(
            &root,
            &first.id,
            None,
            Some("Agent proposal for rooms"),
            None,
            "proposal",
        )
        .expect("propose")
        .expect("revision");
    assert!(fs::read_to_string(&file)
        .expect("file after proposal")
        .contains("reserve and cancel"));
    let proposed = store
        .goal_revisions(&root, &first.id)
        .expect("revisions")
        .into_iter()
        .find(|revision| revision.status == "proposed")
        .expect("proposed revision");
    store
        .approve_goal_edit(&root, &first.id, proposed.revision)
        .expect("approve")
        .expect("goal");
    assert!(fs::read_to_string(&file)
        .expect("file after approval")
        .contains("Agent proposal for rooms"));

    let second = store
        .create_goal(
            &root,
            "Staff tools",
            "Staff mark rooms ready",
            Vec::new(),
            "imported",
        )
        .expect("second goal");
    assert!(fs::read_to_string(&file)
        .expect("active goal kept")
        .contains("Agent proposal for rooms"));

    store
        .set_goal_state(&root, Some(&second.id), None)
        .expect("switch");
    let switched = fs::read_to_string(&file).expect("switched file");
    assert!(switched.starts_with("# Staff tools"));
    assert!(!switched.contains("Agent proposal for rooms"));

    store
        .set_goal_state(&root, Some(""), None)
        .expect("clear active");
    assert!(!file.exists());

    store
        .set_goal_state(&root, Some(&first.id), None)
        .expect("reactivate");
    assert!(file.exists());
    store.delete_goal(&root, &first.id).expect("delete first");
    let fallback = fs::read_to_string(&file).expect("fallback file");
    assert!(fallback.starts_with("# Staff tools"));
    store.delete_goal(&root, &second.id).expect("delete second");
    assert!(!file.exists());
}

#[test]
fn type_definitions_crud_validate_names_and_are_forgotten_with_the_project() {
    let (_dir, store, root) = project_with_store("types-crud");
    let created = store
        .create_type(
            &root,
            &TypeDefinition {
                name: "Wallet".to_owned(),
                kind: "model".to_owned(),
                description: Some(" Guest credit ".to_owned()),
                fields: vec![SchemaField {
                    id: String::new(),
                    name: "balance".to_owned(),
                    field_type: "money".to_owned(),
                    required: true,
                    constraints: Default::default(),
                }],
                definition: "type Wallet = { balance: money }".to_owned(),
                ..TypeDefinition::default()
            },
        )
        .expect("create type");
    assert!(created.id.starts_with("type_"));
    assert_eq!(created.kind, "model");
    assert_eq!(created.description.as_deref(), Some("Guest credit"));
    assert_eq!(created.fields[0].id, "field-1");
    assert!(store
        .create_type(
            &root,
            &TypeDefinition {
                name: "wallet".to_owned(),
                ..TypeDefinition::default()
            }
        )
        .is_err());
    assert!(store
        .create_type(
            &root,
            &TypeDefinition {
                name: "Builtin Default".to_owned(),
                ..TypeDefinition::default()
            }
        )
        .is_ok());
    let listed = store.list_types(&root).expect("list");
    assert_eq!(listed.len(), 2);
    let loaded = store
        .get_type(&root, &created.id)
        .expect("get")
        .expect("found");
    assert_eq!(loaded.name, "Wallet");
    let updated = store
        .update_type(
            &root,
            &created.id,
            &TypeDefinition {
                name: "WalletModel".to_owned(),
                kind: "type".to_owned(),
                fields: Vec::new(),
                definition: "export type WalletModel = string".to_owned(),
                ..TypeDefinition::default()
            },
        )
        .expect("update")
        .expect("updated");
    assert_eq!(updated.name, "WalletModel");
    assert_eq!(updated.kind, "type");
    assert_eq!(updated.created_at, created.created_at);
    assert!(store
        .update_type(
            &root,
            "missing",
            &TypeDefinition {
                name: "X".to_owned(),
                ..TypeDefinition::default()
            }
        )
        .expect("missing update")
        .is_none());
    assert!(store.delete_type(&root, &created.id).expect("delete"));
    assert!(!store
        .delete_type(&root, &created.id)
        .expect("second delete"));
    assert!(store
        .get_type(&root, &created.id)
        .expect("get missing")
        .is_none());

    // A schema and type cross-link only by normalized name; storage stays separate.
    store
        .create_schema(&root, &sample_schema())
        .expect("schema");
    store
        .create_type(
            &root,
            &TypeDefinition {
                name: "Room".to_owned(),
                ..TypeDefinition::default()
            },
        )
        .expect("type same name");
    assert_eq!(store.list_schemas(&root).expect("schemas").len(), 1);
    assert_eq!(store.list_types(&root).expect("types").len(), 2);

    assert!(store.forget(&root).expect("forget"));
    let connection = store.lock();
    let remaining: i64 = connection
        .query_row("SELECT COUNT(*) FROM type_definitions", [], |row| {
            row.get(0)
        })
        .expect("count type rows");
    assert_eq!(remaining, 0);
}
