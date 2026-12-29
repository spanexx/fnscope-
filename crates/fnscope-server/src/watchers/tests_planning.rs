//! Deterministic Planning Watcher and implementation-flow watcher tests.

use super::*;
use fnscope_model::{
    ChangeBlueprint, ChangePatch, GoalRef, PlanPatch, PlanRecord, ProjectBlueprint,
    FLOW_WATCHER_ID, PLANNING_WATCHER_ID,
};
use fnscope_store::Store;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn temp_project(label: &str) -> (PathBuf, std::sync::Arc<Store>) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-planning-watcher-{label}-{}-{stamp}-{}",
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
    (root, std::sync::Arc::new(store))
}

fn seeded_profile(id: &str) -> WatcherProfile {
    // Read the seeded profile so tests assert on the real default mode/tools.
    let tmp = std::env::temp_dir().join(format!(
        "fnscope-watcher-profile-{}-{}-{}",
        id,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let store = Store::open(tmp.join("fnscope.db")).expect("profile store");
    store
        .get_watcher_profile(id)
        .unwrap()
        .expect("seeded profile")
}

fn goal_and_plan(root: &std::path::Path, store: &Store) -> (String, String) {
    let goal = store
        .create_goal(
            root,
            "Hotel booking",
            "Build hotel backend:\n- Rooms and guests\n- Bearer auth",
            vec!["No overbooking".to_owned()],
            "test",
        )
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    let plan = store
        .save_plan(
            root,
            &PlanRecord {
                title: "Hotel plan".to_owned(),
                patches: vec![
                    PlanPatch {
                        id: "p1".to_owned(),
                        title: "Foundation".to_owned(),
                        status: "done".to_owned(),
                        goal_refs: vec![GoalRef {
                            quote: areas[0].quote.clone(),
                            area_id: Some(areas[0].id.clone()),
                        }],
                        ..PlanPatch::default()
                    },
                    PlanPatch {
                        id: "p2".to_owned(),
                        title: "Auth".to_owned(),
                        goal_refs: vec![GoalRef {
                            quote: areas[1].quote.clone(),
                            area_id: Some(areas[1].id.clone()),
                        }],
                        ..PlanPatch::default()
                    },
                    PlanPatch {
                        id: "p3".to_owned(),
                        title: "No overbooking".to_owned(),
                        goal_refs: vec![GoalRef {
                            quote: areas[2].quote.clone(),
                            area_id: Some(areas[2].id.clone()),
                        }],
                        ..PlanPatch::default()
                    },
                ],
                ..PlanRecord::default()
            },
        )
        .expect("plan");
    (goal.id, plan.id)
}

#[test]
fn planning_watcher_reports_clean_progress_as_info_only() {
    let (root, store) = temp_project("planning-clean");
    goal_and_plan(&root, &store);
    let profile = seeded_profile(PLANNING_WATCHER_ID);
    assert_eq!(profile.mode, "nudge");
    let findings = run_checks(&store, &root, &profile).expect("checks");
    assert!(findings.iter().any(|item| item.key == "planning-progress"
        && item.severity == "info"
        && item.detail.contains("1/3 patches done (33%)")));
    assert!(findings
        .iter()
        .any(|item| item.key == "planning-goal-coverage" && item.severity == "info"));
    assert!(!findings.iter().any(|item| item.severity == "warn"));
    let verdict = verdict_for(&profile, &findings);
    assert_eq!(verdict.verdict, "complete");
    assert_eq!(verdict.next_prompt, None);
}

#[test]
fn planning_watcher_flags_uncovered_area_and_stale_plan() {
    let (root, store) = temp_project("planning-stale");
    let goal = store
        .create_goal(&root, "Hotel", "- Rooms\n- Auth", Vec::new(), "test")
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Partial".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "Rooms".to_owned(),
                    goal_refs: vec![GoalRef {
                        quote: areas[0].quote.clone(),
                        area_id: None,
                    }],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("plan");
    // Advance the goal revision so the saved plan targets revision 1.
    store
        .update_goal(
            &root,
            &goal.id,
            "Hotel",
            "- Rooms\n- Auth\n- Invoices",
            Vec::new(),
            "test",
            "advance revision",
        )
        .expect("goal edit");
    let profile = seeded_profile(PLANNING_WATCHER_ID);
    let findings = run_checks(&store, &root, &profile).expect("checks");
    assert!(findings
        .iter()
        .any(|item| item.key == "planning-plan-stale"));
    assert!(findings
        .iter()
        .any(|item| item.key.starts_with("planning-goal-uncovered:")));
    let verdict = verdict_for(&profile, &findings);
    assert_eq!(verdict.verdict, "nudge");
    assert!(verdict.next_prompt.is_some());
}

#[test]
fn flow_watcher_checks_unlinked_changes_tasks_annotations_and_patches() {
    let (root, store) = temp_project("flow-checks");
    let (_goal_id, plan_id) = goal_and_plan(&root, &store);
    store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "Unlinked refactor".to_owned(),
                strategy_id: fnscope_model::PIPELINE_STRATEGY_ID.to_owned(),
                patches: vec![ChangePatch {
                    file_path: "src/lib.rs".to_owned(),
                    base_hash: "sha256:abc".to_owned(),
                    old_text: "old".to_owned(),
                    replacement: "new".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("change");
    store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "No strategy change".to_owned(),
                patches: vec![ChangePatch {
                    file_path: "src/lib.rs".to_owned(),
                    base_hash: "sha256:abc".to_owned(),
                    old_text: "old".to_owned(),
                    replacement: "new".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("second change");
    let annotation = store
        .create_annotation_note(
            &root,
            &fnscope_model::Annotation {
                target_kind: "project".to_owned(),
                target_id: "project".to_owned(),
                title: "Follow up".to_owned(),
                body: "Link me".to_owned(),
                ..fnscope_model::Annotation::default()
            },
        )
        .expect("note");
    let session = store
        .get_or_create_assistant_session(&fnscope_store::canonical_root(&root).unwrap())
        .expect("session");
    store
        .open_agent_scope("s1", &session.id, 1, None, "build", "Scope")
        .expect("scope");
    store
        .append_agent_event(
            &session.id,
            "s1",
            "TasksUpdated",
            None,
            &serde_json::json!({ "tasks": [
                { "id": "t1", "title": "Do work", "status": "in_progress" },
                { "id": "t2", "title": "Ghost", "status": "pending", "patchId": "p_missing" }
            ]})
            .to_string(),
        )
        .expect("event");
    let profile = seeded_profile(FLOW_WATCHER_ID);
    assert_eq!(profile.mode, "nudge");
    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    assert!(findings
        .iter()
        .any(|item| item.key.starts_with("flow-change-no-strategy:")));
    assert!(findings
        .iter()
        .any(|item| item.key.starts_with("flow-change-unlinked:")));
    assert!(findings
        .iter()
        .any(|item| item.key.starts_with("flow-task-unlinked:")));
    assert!(findings
        .iter()
        .any(|item| item.key == "flow-task-unknown-patch:t2" && item.severity == "error"));
    assert!(findings
        .iter()
        .any(|item| item.key == format!("flow-annotation-unlinked:{}", annotation.id)));
    let verdict = verdict_for(&profile, &findings);
    assert_eq!(verdict.verdict, "halt");
    let _ = plan_id;
}

#[test]
fn flow_watcher_flags_in_progress_patch_without_work() {
    let (root, store) = temp_project("flow-patch");
    let goal = store
        .create_goal(&root, "Goal", "- Build API", Vec::new(), "test")
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "API".to_owned(),
                    status: "in_progress".to_owned(),
                    goal_refs: vec![GoalRef {
                        quote: areas[0].quote.clone(),
                        area_id: None,
                    }],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("plan");
    let profile = seeded_profile(FLOW_WATCHER_ID);
    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    assert!(findings
        .iter()
        .any(|item| item.key == "flow-patch-no-work:p1" && item.severity == "warn"));
}

#[test]
fn planning_watcher_llm_findings_are_clamped_to_info() {
    let profile = seeded_profile(PLANNING_WATCHER_ID);
    let raw = r#"{"verdict":"nudge","rationale":"add billing","nextPrompt":"Do billing",
        "findings":[{"key":"std-1","severity":"error","title":"Add billing","detail":"common in hotels"},
                    {"key":"novel-1","severity":"warn","title":"Loyalty","detail":"novel idea"}]}"#;
    let parsed = parse_verdict(raw, &profile);
    assert_eq!(parsed.findings.len(), 2);
    assert!(parsed.findings.iter().all(|item| item.severity == "info"));
    let deterministic = verdict_for(&profile, &[]);
    let combined = combine_verdict(&profile, &deterministic, &parsed);
    assert_eq!(combined.verdict, "complete");
    assert_eq!(combined.next_prompt, None);
}

#[test]
fn flow_watcher_accepts_links_to_any_stored_plan() {
    let (root, store) = temp_project("flow-old-plan");
    let goal = store
        .create_goal(&root, "Goal", "- Build API\n- Auth", Vec::new(), "test")
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    let older = store
        .save_plan(
            &root,
            &PlanRecord {
                id: "plan_older".to_owned(),
                title: "Older plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "API".to_owned(),
                    goal_refs: vec![GoalRef {
                        quote: areas[0].quote.clone(),
                        area_id: None,
                    }],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("older plan");
    std::thread::sleep(std::time::Duration::from_millis(5));
    store
        .save_plan(
            &root,
            &PlanRecord {
                id: "plan_active".to_owned(),
                title: "Active plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p2".to_owned(),
                    title: "Auth".to_owned(),
                    goal_refs: vec![GoalRef {
                        quote: areas[1].quote.clone(),
                        area_id: None,
                    }],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("active plan");
    store
        .create_change_blueprint(
            &root,
            &ChangeBlueprint {
                title: "Work on older plan".to_owned(),
                plan_id: Some(older.id.clone()),
                patch_id: Some("p1".to_owned()),
                strategy_id: fnscope_model::PIPELINE_STRATEGY_ID.to_owned(),
                patches: vec![ChangePatch {
                    file_path: "src/lib.rs".to_owned(),
                    base_hash: "sha256:abc".to_owned(),
                    old_text: "old".to_owned(),
                    replacement: "new".to_owned(),
                    ..ChangePatch::default()
                }],
                ..ChangeBlueprint::default()
            },
        )
        .expect("change linked to older plan");
    let profile = seeded_profile(FLOW_WATCHER_ID);
    let findings = run_checks(&store, &root, &profile).expect("flow checks");
    assert!(!findings
        .iter()
        .any(|item| item.key.starts_with("flow-change-unknown-plan")));
    assert!(!findings
        .iter()
        .any(|item| item.key.starts_with("flow-change-unknown-patch")));
}
