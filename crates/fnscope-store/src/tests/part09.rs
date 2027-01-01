use super::*;

#[test]
fn schema_twenty_migrates_concept_rows_columns_and_plan_skill_ids() {
    let dir = TestDir::new("skill-migrate-19");
    let db = dir.path().join("fnscope.db");
    let root = dir.path().join("project");
    let skill_id;
    let goal_id;
    {
        let store = Store::open(&db).expect("open store");
        store
            .create_project(&root, &sample_blueprint())
            .expect("create project");
        let skill = store
            .create_skill(&root, "Domain first", "entities first", "Plan entities")
            .expect("skill");
        skill_id = skill.id.clone();
        let goal = store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        goal_id = goal.id.clone();
        store
            .set_goal_state(&root, Some(&goal_id), Some(&skill_id))
            .expect("state");
        let plan = store
            .save_plan(
                &root,
                &PlanRecord {
                    title: "Reservations".to_owned(),
                    patches: vec![PlanPatch {
                        title: "First patch".to_owned(),
                        ..PlanPatch::default()
                    }],
                    ..PlanRecord::default()
                },
            )
            .expect("plan");
        assert_eq!(plan.skill_id, fnscope_model::PIPELINE_STRATEGY_ID);
        // Rewind the database to the schema-19 names used before skills.
        let connection = store.lock();
        connection
            .execute_batch(
                "ALTER TABLE project_goal_state RENAME COLUMN active_skill_id TO active_concept_id;
                     ALTER TABLE plans RENAME COLUMN skill_id TO concept_id;
                     ALTER TABLE skills RENAME TO concepts;
                     UPDATE meta SET value = '19' WHERE key = 'schema_version';",
            )
            .expect("rewind to 19");
    }
    let store = Store::open(&db).expect("reopen migrates");
    let state = store.goal_state(&root).expect("state");
    assert_eq!(state.active_goal_id.as_deref(), Some(goal_id.as_str()));
    assert_eq!(state.active_skill_id, skill_id);
    let skills = store.list_skills(&root).expect("skills");
    assert!(skills
        .iter()
        .any(|skill| skill.id == skill_id && skill.name == "Domain first"));
    let plans = store.list_plans(&root).expect("plans");
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].skill_id, fnscope_model::PIPELINE_STRATEGY_ID);
    let connection = store.lock();
    let old_table: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'concepts'",
            [],
            |row| row.get(0),
        )
        .expect("lookup concepts");
    assert_eq!(old_table, 0);
}

#[test]
fn skills_are_materialized_under_agent_skills_folder_and_cleaned_up() {
    let dir = TestDir::new("skill-files");
    let root = dir.path().join("project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    store
        .list_skills(&root)
        .expect("list skills materializes builtins");
    let builtin_file = root
        .join(".agents")
        .join("skills")
        .join("builtin-default")
        .join("SKILL.md");
    let builtin_text = fs::read_to_string(&builtin_file).expect("builtin skill file");
    assert!(builtin_text.contains("name: builtin-default"));
    assert!(builtin_text.contains("description: \"Goal-driven planning"));
    assert!(builtin_text.contains("Schema-by-schema"));
    assert!(builtin_text.contains("Gradual code generation"));

    let custom = store
        .create_skill(
            &root,
            "Domain first",
            "entities before flows",
            "Start with entities\nThen drafts",
        )
        .expect("skill");
    assert_eq!(skill_folder_slug(&custom), "domain-first");
    let custom_dir = root.join(".agents").join("skills").join("domain-first");
    let custom_file = custom_dir.join("SKILL.md");
    let custom_text = fs::read_to_string(&custom_file).expect("custom skill file");
    assert!(custom_text.contains("name: domain-first"));
    assert!(custom_text.contains("# Domain first"));
    assert!(custom_text.contains("entities before flows"));
    assert!(custom_text.contains("Start with entities"));
    assert!(custom_text.contains("Then drafts"));
    assert_eq!(
        store
            .get_skill(&root, &custom.id)
            .expect("get")
            .expect("skill")
            .name,
        "Domain first"
    );

    // Duplicate names (case-insensitive) and slug collisions are rejected.
    assert!(store
        .create_skill(&root, "domain FIRST", "", "other")
        .is_err());
    assert!(store
        .create_skill(&root, "Domain-first", "", "other")
        .is_err());
    assert!(store
        .create_skill(&root, "Builtin Default", "", "other")
        .is_err());

    // Listing an existing project repairs a missing builtin skill file.
    fs::remove_file(&builtin_file).expect("remove builtin file");
    store.list_skills(&root).expect("list skills");
    assert!(builtin_file.exists());

    store
        .update_skill(
            &root,
            &custom.id,
            "Domain first v2",
            "better",
            "Entities, then patches",
        )
        .expect("update")
        .expect("skill");
    let updated_dir = root.join(".agents").join("skills").join("domain-first-v2");
    let updated_text =
        fs::read_to_string(updated_dir.join("SKILL.md")).expect("updated skill file");
    assert!(updated_text.contains("name: domain-first-v2"));
    assert!(updated_text.contains("Domain first v2"));
    assert!(updated_text.contains("Entities, then patches"));
    assert!(!custom_dir.exists(), "renamed skill removes its old folder");

    assert!(store.delete_skill(&root, &custom.id).expect("delete"));
    assert!(!updated_dir.exists());
    assert!(builtin_file.exists());
}

#[test]
fn goal_revisions_stay_user_owned_and_require_approval() {
    let (_dir, store, root) = project_with_store("goal-lifecycle");
    let goal = store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            vec!["No overbooking".to_owned(), " ".to_owned()],
            "imported",
        )
        .expect("create goal");
    assert_eq!(goal.revision, 1);
    assert_eq!(goal.constraints, vec!["No overbooking".to_owned()]);
    assert_eq!(
        store.goal_state(&root).unwrap().active_goal_id.as_deref(),
        Some(goal.id.as_str())
    );

    let proposal = store
        .propose_goal_edit(
            &root,
            &goal.id,
            None,
            Some("Let guests see availability before reserving"),
            None,
            "adds availability",
        )
        .expect("propose")
        .expect("revision");
    assert_eq!(proposal.revision, 2);
    assert_eq!(proposal.status, "proposed");
    assert_eq!(proposal.author, "agent");
    assert_eq!(
        store.get_goal(&root, &goal.id).unwrap().unwrap().intent,
        "Let guests reserve rooms",
        "a proposal must not change the live goal"
    );

    let edited = store
        .update_goal(
            &root,
            &goal.id,
            "Book rooms",
            "Guests reserve rooms and see confirmation",
            vec!["No overbooking".to_owned()],
            "user",
            "user edit",
        )
        .expect("update")
        .expect("goal");
    assert_eq!(edited.revision, 3);
    assert_eq!(edited.intent, "Guests reserve rooms and see confirmation");
    let revisions = store.goal_revisions(&root, &goal.id).expect("history");
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[2].author, "user");
    assert_eq!(revisions[2].status, "approved");

    let rejected = store
        .propose_goal_edit(&root, &goal.id, Some("Rewritten"), None, None, "try")
        .expect("propose")
        .expect("revision");
    assert_eq!(rejected.revision, 4);
    let rejected_row = store
        .reject_goal_edit(&root, &goal.id, rejected.revision)
        .expect("reject")
        .expect("row");
    assert_eq!(rejected_row.status, "rejected");
    assert_eq!(
        store.get_goal(&root, &goal.id).unwrap().unwrap().intent,
        "Guests reserve rooms and see confirmation"
    );

    let approved_proposal = store
        .propose_goal_edit(
            &root,
            &goal.id,
            None,
            Some("Guests reserve rooms, see availability and pay"),
            None,
            "approved later",
        )
        .expect("propose")
        .expect("revision");
    assert_eq!(approved_proposal.revision, 5);
    let approved = store
        .approve_goal_edit(&root, &goal.id, approved_proposal.revision)
        .expect("approve")
        .expect("goal");
    assert_eq!(
        approved.intent,
        "Guests reserve rooms, see availability and pay"
    );
    assert_eq!(approved.revision, 5);
    assert!(store
        .approve_goal_edit(&root, &goal.id, 1)
        .expect("old revision")
        .is_none());
}

#[test]
fn skills_include_builtin_and_support_custom_swap_and_delete() {
    let (_dir, store, root) = project_with_store("skill-crud");
    let skills = store.list_skills(&root).expect("list");
    assert_eq!(skills[0].id, DEFAULT_SKILL_ID);
    assert!(skills[0].builtin);
    assert!(skills[0].instructions.contains("Schema-by-schema"));
    assert!(store
        .update_skill(&root, DEFAULT_SKILL_ID, "Builtin", "", "changed")
        .is_err());
    assert!(store.delete_skill(&root, DEFAULT_SKILL_ID).is_err());

    let custom = store
        .create_skill(
            &root,
            "Domain first",
            "entities first",
            "Start with entities\nThen drafts",
        )
        .expect("create skill");
    assert!(!custom.builtin);
    let state = store
        .set_goal_state(&root, None, Some(&custom.id))
        .expect("select custom");
    assert_eq!(state.active_skill_id, custom.id);
    let context = store.goal_context(&root).expect("context");
    assert_eq!(context.skill.name, "Domain first");
    assert!(context.skill.instructions.contains("Then drafts"));

    let updated = store
        .update_skill(
            &root,
            &custom.id,
            "Domain first v2",
            "better",
            "Entities, then patches",
        )
        .expect("update")
        .expect("skill");
    assert_eq!(updated.name, "Domain first v2");
    assert!(store
        .get_skill(&root, &custom.id)
        .unwrap()
        .unwrap()
        .instructions
        .contains("patches"));

    assert!(store.delete_skill(&root, &custom.id).expect("delete"));
    let state = store.goal_state(&root).expect("state");
    assert_eq!(state.active_skill_id, DEFAULT_SKILL_ID);
    assert_eq!(
        store.list_skills(&root).expect("list").len(),
        fnscope_model::builtin_skills().len()
    );

    // The mode cookbooks are read-only like the default planner.
    for id in [
        fnscope_model::CLI_SKILL_ID,
        fnscope_model::MCP_SKILL_ID,
        fnscope_model::CODE_SKILL_ID,
    ] {
        assert!(store.update_skill(&root, id, "x", "", "y").is_err(), "{id}");
        assert!(store.delete_skill(&root, id).is_err(), "{id}");
        assert!(store.get_skill(&root, id).expect("get").is_some(), "{id}");
    }
    assert!(store
        .create_skill(&root, "fnscope-evil", "", "instructions")
        .is_err());
}

#[test]
fn goal_proposals_and_approvals_show_in_source_control() {
    let (_dir, store, root) = project_with_store("goal-source-control");
    let goal = store
        .create_goal(&root, "Ship orders", "Let customers order", Vec::new(), "")
        .expect("create goal");
    let proposal = store
        .propose_goal_edit(
            &root,
            &goal.id,
            None,
            Some("Let customers order and pay"),
            None,
            "reformat goal",
        )
        .expect("propose")
        .expect("revision");
    let pending = store
        .pending_goal_proposal_changes(&root, 50)
        .expect("pending proposals");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, "goal");
    assert!(pending[0].id.starts_with("goalproposal:"));
    assert!(pending[0].reviewed_at.is_none());
    assert!(pending[0]
        .diff_text
        .as_deref()
        .unwrap_or("")
        .contains("order and pay"));
    let before = store
        .list_source_control_artifacts(&root, 50)
        .expect("artifacts before");
    store
        .approve_goal_edit(&root, &goal.id, proposal.revision)
        .expect("approve")
        .expect("approved goal");
    assert!(store
        .pending_goal_proposal_changes(&root, 50)
        .expect("pending after approve")
        .is_empty());
    let after = store
        .list_source_control_artifacts(&root, 50)
        .expect("artifacts after");
    assert_eq!(after.len(), before.len() + 1);
    let approved_row = after
        .iter()
        .find(|row| row.kind == "goal" && row.change_kind == "modified" && row.source == "agent")
        .expect("approved goal change recorded");
    assert!(approved_row
        .diff_text
        .as_deref()
        .unwrap_or("")
        .contains("order and pay"));

    let rejected = store
        .propose_goal_edit(&root, &goal.id, None, Some("Never mind"), None, "reject me")
        .expect("propose rejected")
        .expect("revision");
    assert_eq!(
        store
            .pending_goal_proposal_changes(&root, 50)
            .expect("pending rejected")
            .len(),
        1
    );
    store
        .reject_goal_edit(&root, &goal.id, rejected.revision)
        .expect("reject")
        .expect("rejected row");
    assert!(store
        .pending_goal_proposal_changes(&root, 50)
        .expect("pending after reject")
        .is_empty());
    assert_eq!(
        store
            .list_source_control_artifacts(&root, 50)
            .expect("artifacts after reject")
            .len(),
        after.len()
    );
}
