//! Blueprint traceability watcher backstop tests.

use super::*;
use fnscope_model::{
    goal_areas, GoalRef, PlanPatch, PlanRecord, ProjectBlueprint, SchemaRecord, FLOW_WATCHER_ID,
};
use fnscope_store::{CreateSchemaOutcome, Store};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn temp_project(label: &str) -> (PathBuf, Store) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-traceability-watcher-{label}-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("project dir");
    let store = Store::open(dir.join("fnscope.db")).expect("store");
    store
        .create_project(
            &root,
            &ProjectBlueprint {
                name: label.to_owned(),
                language: "Rust".to_owned(),
                framework: None,
                database: None,
                notes: None,
            },
        )
        .expect("create project");
    (root, store)
}

fn seeded_profile(id: &str) -> WatcherProfile {
    let tmp = std::env::temp_dir().join(format!(
        "fnscope-traceability-profile-{id}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let store = Store::open(tmp.join("fnscope.db")).expect("profile store");
    store
        .get_watcher_profile(id)
        .unwrap()
        .expect("seeded profile")
}

#[test]
fn flow_watcher_warns_about_legacy_unlinked_done_patch_until_backfilled() {
    let (root, store) = temp_project("legacy-links");
    let goal = store
        .create_goal(&root, "Hotel", "- Build API", Vec::new(), "test")
        .expect("goal");
    let areas = goal_areas(&goal);
    let goal_refs = vec![GoalRef {
        quote: areas[0].quote.clone(),
        area_id: None,
    }];
    let plan = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "API".to_owned(),
                    status: "done".to_owned(),
                    goal_refs: goal_refs.clone(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("empty blueprint exempts linked validation");
    let profile = seeded_profile(FLOW_WATCHER_ID);
    assert!(
        profile.instructions.contains("patches-no-blueprint-links"),
        "flow watcher instructions should explain the backstop: {}",
        profile.instructions
    );
    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    assert!(
        !findings
            .iter()
            .any(|item| item.key == "patches-no-blueprint-links"),
        "empty blueprint must not emit the warning"
    );

    let schema = match store
        .create_schema(
            &root,
            &SchemaRecord {
                id: String::new(),
                name: "Room".to_owned(),
                description: None,
                fields: Vec::new(),
                relations: Vec::new(),
                origin: "authored".to_owned(),
                source_file: None,
            },
        )
        .expect("schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("duplicate schema"),
    };

    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    let warning = findings
        .iter()
        .find(|item| item.key == "patches-no-blueprint-links")
        .expect("legacy unlinked done patch must warn");
    assert_eq!(warning.severity, "warn");
    assert!(warning.detail.contains("p1"));
    let verdict = verdict_for(&profile, &findings);
    assert_eq!(verdict.verdict, "nudge");

    store
        .save_plan(
            &root,
            &PlanRecord {
                id: plan.id.clone(),
                title: plan.title.clone(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "API".to_owned(),
                    status: "done".to_owned(),
                    schema_ids: vec![schema.id],
                    goal_refs,
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("backfill done patch with stored schema id");
    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    assert!(
        !findings
            .iter()
            .any(|item| item.key == "patches-no-blueprint-links"),
        "backfilled done patch must clear the warning"
    );
}
