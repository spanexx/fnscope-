//! Tests for `.agents/strategy.yaml`, bundled skills, route validation and archival.

use super::*;

fn manifest_yaml(id: &str, new_feature: &str, supporting: &[&str]) -> String {
    let supporting = supporting.join(", ");
    format!(
        "schemaVersion: 1\nid: {id}\nname: Team Flow {id}\ndescription: Custom workflow\nroutes:\n  new_feature:\n    skill: {new_feature}\n    required_docs: [GRILL, PRD-TRD, IMPL]\n  bug_or_gap:\n    skill: surgical-change\n    sync_docs: true\nsupporting_skills: [{supporting}]\n"
    )
}

#[test]
fn strategy_manifest_auto_activates_explicit_selection_wins_and_detach_falls_back() {
    let (_dir, store, root) = project_with_store("strategy-manifest-active");
    let status = store
        .strategy_manifest_status(&root)
        .expect("default status");
    assert_eq!(status.source, "default");
    assert!(!status.present);
    assert!(status.valid);
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );
    let folder = root.join(".agents/skills/team-plan");
    fs::create_dir_all(&folder).expect("skill folder");
    fs::write(
        folder.join("SKILL.md"),
        "---\nname: team-plan\ndescription: \"Team planning\"\n---\n\n# Team plan\n\nPlan in team batches.\n",
    )
    .expect("skill file");

    let yaml = manifest_yaml("team-flow", "team-plan", &["team-plan", "tdd"]);
    let saved = store
        .save_strategy_manifest(&root, &yaml)
        .expect("save manifest");
    assert!(!saved.replaced);
    assert!(saved.manifest.valid);
    assert_eq!(saved.manifest.source, "project");
    assert!(saved.manifest.present);
    assert_eq!(saved.state.active_strategy_id, "team-flow");
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        "team-flow"
    );
    let strategies = store.list_execution_strategies(&root).expect("strategies");
    assert_eq!(strategies.len(), 3);
    let manifest_strategy = strategies
        .iter()
        .find(|item| item.id == "team-flow")
        .expect("manifest strategy");
    assert!(!manifest_strategy.builtin);
    assert_eq!(manifest_strategy.source, "project");
    assert_eq!(manifest_strategy.routes.new_feature.skill, "team-plan");
    assert_eq!(
        manifest_strategy.routes.new_feature.required_docs,
        vec!["GRILL".to_owned(), "PRD-TRD".to_owned(), "IMPL".to_owned()]
    );
    assert!(manifest_strategy.routes.bug_or_gap.sync_docs);
    assert!(manifest_strategy
        .supporting_skills
        .iter()
        .any(|slug| slug == "tdd"));
    assert!(manifest_strategy
        .instructions
        .contains(".agents/strategy.yaml"));
    assert!(manifest_strategy.instructions.contains("team-plan"));
    assert_eq!(
        store
            .get_execution_strategy(&root, "team-flow")
            .expect("get")
            .expect("found")
            .id,
        "team-flow"
    );

    // Listing builtin skills keeps them in memory and writes nothing to disk.
    store.list_skills(&root).expect("list builtins");
    for skill in fnscope_model::builtin_skills() {
        let slug = fnscope_model::skill_folder_slug(&skill);
        assert!(
            !root.join(".agents").join("skills").join(&slug).exists(),
            "builtin {slug} must not materialize on list/read"
        );
    }

    // Explicit materialization writes only the selected bundled skill and companions.
    let materialized = store
        .materialize_skill(&root, "feature-pipeline")
        .expect("materialize selected")
        .expect("feature-pipeline builtin");
    assert_eq!(materialized.id, "feature-pipeline");
    let pipeline_file = root.join(".agents/skills/feature-pipeline/SKILL.md");
    assert_eq!(
        fs::read(&pipeline_file).expect("pipeline skill file"),
        fnscope_model::bundled_skill_file("feature-pipeline", "SKILL.md")
            .expect("bundled pipeline skill")
    );
    assert!(root
        .join(".agents/skills/feature-pipeline/PRD-TRD-FORMAT.md")
        .is_file());
    assert!(root
        .join(".agents/skills/feature-pipeline/IMPL-FORMAT.md")
        .is_file());
    assert!(!root.join(".agents/skills/tdd").exists());
    assert!(!root.join(".agents/skills/builtin-default").exists());

    // Explicit selection of another strategy wins over manifest auto-activation.
    let explicit = store
        .set_active_strategy(&root, fnscope_model::SURGICAL_STRATEGY_ID)
        .expect("explicit select");
    assert_eq!(
        explicit.active_strategy_id,
        fnscope_model::SURGICAL_STRATEGY_ID
    );
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        fnscope_model::SURGICAL_STRATEGY_ID
    );
    let replacement = manifest_yaml("team-flow-2", "feature-pipeline", &["tdd"]);
    let replaced = store
        .save_strategy_manifest(&root, &replacement)
        .expect("replace manifest");
    assert!(replaced.replaced);
    assert_eq!(
        replaced.state.active_strategy_id,
        fnscope_model::SURGICAL_STRATEGY_ID
    );
    assert_eq!(replaced.archived_skills.len(), 1);
    assert_eq!(replaced.archived_skills[0].name, "team-plan");

    let detached = store
        .detach_strategy_manifest(&root)
        .expect("detach manifest");
    assert!(detached.detached);
    assert!(!root.join(".agents/strategy.yaml").exists());
    assert_eq!(detached.manifest.source, "default");
    assert_eq!(
        detached.state.active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );
    assert!(root.join(".agents/skills/team-plan/SKILL.md").is_file());
    assert!(root
        .join(".agents/skills/team-plan/.fnscope-archived")
        .is_file());
}

#[test]
fn invalid_strategy_manifest_surfaces_errors_and_falls_back_to_default() {
    let (_dir, store, root) = project_with_store("strategy-manifest-invalid");
    let bad = "schemaVersion: 2\nid: broken\nname: Broken\nroutes:\n  new_feature:\n    skill: feature-pipeline\n  bug_or_gap:\n    skill: surgical-change\n";
    let error = store
        .save_strategy_manifest(&root, bad)
        .expect_err("invalid version must fail")
        .to_string();
    assert!(error.contains("schemaVersion"), "{error}");
    assert!(!root.join(".agents/strategy.yaml").exists());

    fs::create_dir_all(root.join(".agents")).expect(".agents dir");
    fs::write(root.join(".agents/strategy.yaml"), bad).expect("bad file");
    let status = store.strategy_manifest_status(&root).expect("status");
    assert_eq!(status.source, "project");
    assert!(status.present);
    assert!(!status.valid);
    assert!(status.error.unwrap_or_default().contains("schemaVersion"));
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );
    let strategies = store.list_execution_strategies(&root).expect("strategies");
    assert!(!strategies.iter().any(|item| item.id == "broken"));
    assert!(strategies
        .iter()
        .any(|item| item.id == fnscope_model::PIPELINE_STRATEGY_ID));
    let validated = store
        .validate_strategy_manifest_yaml(&root, bad)
        .expect("validate");
    assert!(!validated.valid);

    let missing = manifest_yaml("missing-flow", "ghost-skill", &["ghost-skill"]);
    fs::write(root.join(".agents/strategy.yaml"), &missing).expect("missing skill file");
    let status = store.strategy_manifest_status(&root).expect("status");
    assert!(!status.valid);
    assert_eq!(status.missing_skills, vec!["ghost-skill".to_owned()]);
    assert!(status
        .error
        .unwrap_or_default()
        .contains("missing or archived skill"));
    let error = store
        .save_strategy_manifest(&root, &missing)
        .expect_err("missing skill must fail")
        .to_string();
    assert!(error.contains("ghost-skill"), "{error}");
}

#[test]
fn replacing_strategy_archives_custom_skills_without_deleting_and_allows_explicit_delete() {
    let (_dir, store, root) = project_with_store("strategy-archive");
    let custom = store
        .create_skill(&root, "Team plan", "Team planning", "Plan in team batches.")
        .expect("custom skill");
    let skill_id = custom.id.clone();
    store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "test",
        )
        .expect("goal");
    let first = manifest_yaml("team-flow", "team-plan", &["team-plan", "tdd"]);
    let saved = store
        .save_strategy_manifest(&root, &first)
        .expect("save manifest");
    assert_eq!(saved.state.active_strategy_id, "team-flow");
    let state = store
        .set_goal_state(&root, None, Some(&skill_id))
        .expect("select custom active skill");
    assert_eq!(state.active_skill_id, skill_id);

    let plan = store
        .save_plan(
            &root,
            &PlanRecord {
                skill_id: "team-plan".to_owned(),
                title: "Team plan".to_owned(),
                patches: vec![PlanPatch {
                    title: "First patch".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("plan uses route skill");
    assert_eq!(plan.skill_id, skill_id);
    let rejected = store
        .save_plan(
            &root,
            &PlanRecord {
                skill_id: DEFAULT_SKILL_ID.to_owned(),
                title: "Wrong skill".to_owned(),
                patches: vec![PlanPatch {
                    title: "First patch".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect_err("non-route skill must fail")
        .to_string();
    assert!(
        rejected.contains("not allowed by active strategy `team-flow`"),
        "{rejected}"
    );
    assert!(rejected.contains("team-plan"), "{rejected}");
    assert!(rejected.contains("supporting_skills"), "{rejected}");

    let second = manifest_yaml("team-flow-2", "feature-pipeline", &["tdd"]);
    let replaced = store
        .save_strategy_manifest(&root, &second)
        .expect("replace manifest");
    assert!(replaced.replaced);
    assert_eq!(replaced.state.active_strategy_id, "team-flow-2");
    assert_eq!(replaced.state.active_skill_id, DEFAULT_SKILL_ID);
    assert_eq!(replaced.archived_skills.len(), 1);
    assert_eq!(replaced.archived_skills[0].id, skill_id);
    assert!(replaced.archived_skills[0].archived);

    let folder = root.join(".agents/skills/team-plan");
    assert!(folder.join("SKILL.md").is_file());
    assert!(folder.join(".fnscope-archived").is_file());
    assert!(fs::read_to_string(folder.join("SKILL.md"))
        .expect("preserved skill")
        .contains("Team plan"));
    let active = store.list_skills(&root).expect("active skills");
    assert!(!active.iter().any(|skill| skill.id == skill_id));
    let archived = store.list_archived_skills(&root).expect("archived skills");
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].id, skill_id);
    assert!(archived[0].archived);
    let inspected = store
        .get_skill(&root, "team-plan")
        .expect("inspect by slug")
        .expect("archived skill");
    assert_eq!(inspected.id, skill_id);
    assert!(inspected.archived);

    assert!(store.set_goal_state(&root, None, Some(&skill_id)).is_err());
    assert!(store.set_active_strategy(&root, "team-flow").is_err());
    let archived_manifest_error = store
        .save_strategy_manifest(&root, &first)
        .expect_err("archived skill cannot satisfy manifest")
        .to_string();
    assert!(
        archived_manifest_error.contains("team-plan"),
        "{archived_manifest_error}"
    );
    assert!(store
        .update_skill(&root, &skill_id, "New name", "", "new body")
        .is_err());
    let archived_plan_error = store
        .save_plan(
            &root,
            &PlanRecord {
                skill_id: skill_id.clone(),
                title: "Archived skill".to_owned(),
                patches: vec![PlanPatch {
                    title: "First".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect_err("archived skill cannot be used in a plan")
        .to_string();
    assert!(
        archived_plan_error.contains("not allowed by active strategy `team-flow-2`"),
        "{archived_plan_error}"
    );

    assert!(store
        .delete_skill(&root, &skill_id)
        .expect("explicit delete"));
    assert!(!folder.exists());
    assert!(store
        .list_archived_skills(&root)
        .expect("archived skills")
        .is_empty());
    assert_eq!(
        store.list_skills(&root).expect("active skills").len(),
        fnscope_model::builtin_skills().len()
    );
    for builtin in [
        "feature-pipeline",
        "surgical-change",
        "tdd",
        "grill-with-docs",
    ] {
        assert!(store.delete_skill(&root, builtin).is_err(), "{builtin}");
        assert!(
            store.update_skill(&root, builtin, "x", "", "y").is_err(),
            "{builtin}"
        );
    }
}

#[test]
fn detaching_archives_old_custom_skills_and_builtin_skills_stay_protected() {
    let (_dir, store, root) = project_with_store("strategy-detach-archive");
    let custom = store
        .create_skill(&root, "Detach plan", "Detach testing", "Detach body.")
        .expect("custom skill");
    let skill_id = custom.id.clone();
    let first = manifest_yaml("detach-flow", "detach-plan", &["detach-plan"]);
    let saved = store
        .save_strategy_manifest(&root, &first)
        .expect("save manifest");
    assert_eq!(saved.state.active_strategy_id, "detach-flow");
    let detached = store
        .detach_strategy_manifest(&root)
        .expect("detach manifest");
    assert!(detached.detached);
    assert_eq!(detached.archived_skills.len(), 1);
    assert_eq!(detached.archived_skills[0].id, skill_id);
    assert_eq!(
        detached.state.active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );
    assert!(root.join(".agents/skills/detach-plan/SKILL.md").is_file());
    assert!(root
        .join(".agents/skills/detach-plan/.fnscope-archived")
        .is_file());
    assert!(!root
        .join(".agents/skills/feature-pipeline/.fnscope-archived")
        .exists());
    assert!(store.delete_skill(&root, &skill_id).expect("delete"));
    assert!(!store
        .delete_skill(&root, "detach-plan")
        .expect("already deleted"));
}

#[test]
fn legacy_json_strategy_keeps_working_without_route_validation() {
    let (_dir, store, root) = project_with_store("strategy-legacy-json");
    store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "test",
        )
        .expect("goal");
    let custom_dir = root.join(".agents").join("strategies");
    fs::create_dir_all(&custom_dir).expect("legacy dir");
    fs::write(
        custom_dir.join("team-legacy.json"),
        serde_json::json!({
            "id": "team-legacy",
            "name": "Team legacy",
            "description": "Legacy manifest",
            "instructions": "Plan then preview then apply.",
            "kind": "pipeline",
            "workflow": ["goal", "change"]
        })
        .to_string(),
    )
    .expect("legacy manifest");
    let strategies = store.list_execution_strategies(&root).expect("list");
    assert!(strategies
        .iter()
        .any(|item| item.id == "team-legacy" && item.source == "legacy"));
    let selected = store
        .set_active_strategy(&root, "team-legacy")
        .expect("select legacy");
    assert_eq!(selected.active_strategy_id, "team-legacy");
    let plan = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Legacy plan".to_owned(),
                patches: vec![PlanPatch {
                    title: "First".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("legacy strategy has no route rules");
    assert_eq!(plan.skill_id, DEFAULT_SKILL_ID);
}
