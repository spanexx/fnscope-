//! Tests for schema 34 planning links, strategy catalog and built-in watchers.

use super::*;

#[test]
fn builtin_watcher_profiles_seed_once_and_cannot_be_deleted() {
    let dir = TestDir::new("planning-watchers");
    let db = dir.path().join("fnscope.db");
    let store = Store::open(&db).expect("open store");
    let profiles = store.list_watcher_profiles().expect("list");
    let planning = profiles
        .iter()
        .find(|profile| profile.id == fnscope_model::PLANNING_WATCHER_ID)
        .expect("planning watcher");
    let flow = profiles
        .iter()
        .find(|profile| profile.id == fnscope_model::FLOW_WATCHER_ID)
        .expect("flow watcher");
    assert_eq!(planning.mode, "nudge");
    assert_eq!(flow.mode, "nudge");
    assert!(planning.instructions.contains("Planning Watcher"));
    assert!(store
        .delete_watcher_profile(fnscope_model::PLANNING_WATCHER_ID)
        .is_err());
    drop(store);
    // Reopening does not duplicate the seeded profiles.
    let store = Store::open(&db).expect("reopen store");
    let count = store
        .list_watcher_profiles()
        .expect("list")
        .into_iter()
        .filter(|profile| profile.id == fnscope_model::PLANNING_WATCHER_ID)
        .count();
    assert_eq!(count, 1);
}

#[test]
fn execution_strategy_catalog_loads_custom_manifests_and_persists_active() {
    let (_dir, store, root) = project_with_store("planning-strategies");
    let strategies = store.list_execution_strategies(&root).expect("list");
    assert_eq!(strategies.len(), 2);
    assert_eq!(strategies[0].id, fnscope_model::PIPELINE_STRATEGY_ID);
    assert_eq!(strategies[1].id, fnscope_model::SURGICAL_STRATEGY_ID);
    let state = store.goal_state(&root).expect("state");
    assert_eq!(
        state.active_strategy_id,
        fnscope_model::PIPELINE_STRATEGY_ID
    );

    let custom_dir = root.join(".agents").join("strategies");
    std::fs::create_dir_all(&custom_dir).expect("strategies dir");
    std::fs::write(
        custom_dir.join("team-flow.json"),
        serde_json::json!({
            "id": "team-flow",
            "name": "Team flow",
            "description": "Custom handoff flow",
            "instructions": "Plan then preview then apply.",
            "kind": "pipeline",
            "watcherMode": "nudge",
            "workflow": ["goal", "change"]
        })
        .to_string(),
    )
    .expect("write manifest");
    let listed = store.list_execution_strategies(&root).expect("custom list");
    assert!(listed
        .iter()
        .any(|item| item.id == "team-flow" && !item.builtin));
    assert!(store.strategy_known(&root, "team-flow"));

    let updated = store
        .set_active_strategy(&root, "team-flow")
        .expect("select");
    assert_eq!(updated.active_strategy_id, "team-flow");
    assert_eq!(
        store.goal_state(&root).expect("state").active_strategy_id,
        "team-flow"
    );
    assert!(store.set_active_strategy(&root, "ghost-flow").is_err());
}

#[test]
fn plan_goal_refs_validate_round_trip_and_explain_unknown_dependency() {
    let (_dir, store, root) = project_with_store("planning-goal-refs");
    let goal = store
        .create_goal(
            &root,
            "Hotel booking",
            "Build hotel backend:\n- Rooms and guests\n- Bearer auth",
            vec!["No overbooking".to_owned()],
            "test",
        )
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    assert_eq!(areas.len(), 3);

    let bad_quote = store.save_plan(
        &root,
        &PlanRecord {
            title: "Bad".to_owned(),
            patches: vec![PlanPatch {
                id: "p1".to_owned(),
                title: "Ghost".to_owned(),
                goal_refs: vec![fnscope_model::GoalRef {
                    quote: "Mobile app".to_owned(),
                    area_id: None,
                }],
                ..PlanPatch::default()
            }],
            ..PlanRecord::default()
        },
    );
    assert!(bad_quote.is_err());

    let bad_dependency = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Bad dep".to_owned(),
                patches: vec![PlanPatch {
                    title: "Auto".to_owned(),
                    depends_on: vec!["p1-foundation".to_owned()],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect_err("unknown dependency");
    let message = format!("{bad_dependency}");
    assert!(message.contains("depends on unknown patch: p1-foundation"));
    assert!(message.contains("supplied patch ids"));

    let saved = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Hotel plan".to_owned(),
                patches: vec![
                    PlanPatch {
                        id: "p1-foundation".to_owned(),
                        title: "Foundation".to_owned(),
                        goal_refs: vec![
                            fnscope_model::GoalRef {
                                quote: areas[0].quote.clone(),
                                area_id: Some(areas[0].id.clone()),
                            },
                            fnscope_model::GoalRef {
                                quote: areas[0].quote.clone(),
                                area_id: Some(areas[0].id.clone()),
                            },
                        ],
                        status: "done".to_owned(),
                        ..PlanPatch::default()
                    },
                    PlanPatch {
                        id: "p2-auth".to_owned(),
                        title: "Auth".to_owned(),
                        goal_refs: vec![fnscope_model::GoalRef {
                            quote: "Bearer auth".to_owned(),
                            area_id: Some(areas[1].id.clone()),
                        }],
                        depends_on: vec!["p1-foundation".to_owned()],
                        ..PlanPatch::default()
                    },
                ],
                ..PlanRecord::default()
            },
        )
        .expect("save plan");
    let loaded = store.get_plan(&root, &saved.id).unwrap().unwrap();
    assert_eq!(loaded.patches[0].goal_refs.len(), 2);
    let progress = fnscope_model::plan_progress(&goal, &loaded);
    assert_eq!(progress.done_patches, 1);
    assert_eq!(progress.covered_areas, 2);
    assert_eq!(progress.total_areas, 3);
}

#[test]
fn annotations_and_change_blueprints_persist_plan_patch_and_strategy_links() {
    let (_dir, store, root) = project_with_store("planning-work-links");
    let goal = store
        .create_goal(&root, "Goal", "- Build API", Vec::new(), "test")
        .expect("goal");
    let plan = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "API".to_owned(),
                    goal_refs: vec![fnscope_model::GoalRef {
                        quote: "Build API".to_owned(),
                        area_id: None,
                    }],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("plan");
    assert_eq!(plan.goal_id, goal.id);

    let annotation = store
        .create_annotation(
            &root,
            &Annotation {
                target_kind: "project".to_owned(),
                target_id: goal.id.clone(),
                title: "Fix auth".to_owned(),
                body: "Use bearer auth".to_owned(),
                plan_id: Some(plan.id.clone()),
                patch_id: Some("p1".to_owned()),
                ..Annotation::default()
            },
        )
        .expect("annotation");
    assert_eq!(annotation.plan_id.as_deref(), Some(plan.id.as_str()));
    assert_eq!(annotation.patch_id.as_deref(), Some("p1"));
    let listed = store.list_annotations(&root, None).expect("list");
    assert_eq!(listed[0].patch_id.as_deref(), Some("p1"));

    let change = store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "Auth fix".to_owned(),
                summary: "Minimal hunk".to_owned(),
                plan_id: Some(plan.id.clone()),
                patch_id: Some("p1".to_owned()),
                strategy_id: fnscope_model::SURGICAL_STRATEGY_ID.to_owned(),
                annotation_ids: vec![annotation.id.clone()],
                patches: vec![ChangePatch {
                    file_path: "src/server.ts".to_owned(),
                    base_hash: "sha256:abc".to_owned(),
                    old_text: "old".to_owned(),
                    replacement: "new".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("change");
    let loaded = store
        .get_change_blueprint(&root, &change.id)
        .unwrap()
        .unwrap();
    assert_eq!(loaded.plan_id.as_deref(), Some(plan.id.as_str()));
    assert_eq!(loaded.patch_id.as_deref(), Some("p1"));
    assert_eq!(loaded.strategy_id, fnscope_model::SURGICAL_STRATEGY_ID);

    let unknown_patch = store.create_change_blueprint(
        &root,
        &ChangeBlueprint {
            title: "Bad link".to_owned(),
            plan_id: Some(plan.id.clone()),
            patch_id: Some("p_missing".to_owned()),
            patches: vec![ChangePatch {
                file_path: "src/server.ts".to_owned(),
                base_hash: "sha256:abc".to_owned(),
                old_text: "old".to_owned(),
                replacement: "new".to_owned(),
                ..ChangePatch::default()
            }],
            ..ChangeBlueprint::default()
        },
    );
    assert!(unknown_patch.is_err());
}
