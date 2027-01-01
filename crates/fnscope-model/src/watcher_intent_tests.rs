//! Unit tests for canonical watcher intent extraction and freshness.

use super::*;
use crate::{GoalRef, PlanPatch, PlanRecord, FLOW_WATCHER_ID, PLANNING_WATCHER_ID};

fn context() -> GoalContext {
    let goal = GoalRecord {
        id: "goal_1".to_owned(),
        title: "Hotel".to_owned(),
        intent: "Build hotel backend:\n- Rooms and guests\n- Auth, RBAC and tenant isolation"
            .to_owned(),
        constraints: vec![],
        revision: 2,
        ..GoalRecord::default()
    };
    let areas = goal_areas(&goal);
    let plan = PlanRecord {
        id: "plan_1".to_owned(),
        goal_id: goal.id.clone(),
        goal_revision: goal.revision,
        updated_at: "2027-01-01T00:00:00Z".to_owned(),
        patches: vec![
            PlanPatch {
                id: "patch_a".to_owned(),
                title: "Architecture & Blueprint map".to_owned(),
                status: "planned".to_owned(),
                goal_refs: vec![GoalRef {
                    quote: areas[0].quote.clone(),
                    area_id: Some(areas[0].id.clone()),
                }],
                ..PlanPatch::default()
            },
            PlanPatch {
                id: "patch_b".to_owned(),
                title: "Auth, RBAC and tenant isolation".to_owned(),
                status: "planned".to_owned(),
                goal_refs: vec![GoalRef {
                    quote: areas[1].quote.clone(),
                    area_id: Some(areas[1].id.clone()),
                }],
                ..PlanPatch::default()
            },
        ],
        ..PlanRecord::default()
    };
    GoalContext {
        goal: Some(goal),
        plan: Some(plan),
        ..GoalContext::default()
    }
}

#[test]
fn two_watcher_prompts_for_patch_three_share_one_canonical_key() {
    let ctx = context();
    let flow = watcher_intent(
        FLOW_WATCHER_ID,
        &[("flow-patch-no-work:patch_b".to_owned(), "warn".to_owned())],
        "Start patch 2 (Auth, RBAC and tenant isolation): author schemas.",
        &ctx,
    );
    let planning = watcher_intent(
        PLANNING_WATCHER_ID,
        &[],
        "Start patch 2 (Auth, RBAC and tenant isolation) from the blueprint; add quoted goalRefs.",
        &ctx,
    );
    assert_eq!(flow.key, "patch:plan_1:patch_b");
    assert_eq!(planning.key, flow.key);
    assert!(flow.priority > planning.priority);
    assert!(WatcherStateView::from_context(&ctx)
        .freshness(&flow)
        .is_fresh());
}

#[test]
fn done_patch_is_satisfied_and_changed_plan_is_stale() {
    let ctx = context();
    let intent = watcher_intent(
        FLOW_WATCHER_ID,
        &[],
        "Implement patch 2 (Auth, RBAC and tenant isolation).",
        &ctx,
    );
    let mut done_context = ctx.clone();
    done_context.plan.as_mut().expect("plan").patches[1].status = "done".to_owned();
    let view = WatcherStateView::from_context(&done_context);
    assert!(matches!(
        view.freshness(&intent),
        WatcherFreshness::Satisfied(_)
    ));
    let mut changed_context = ctx.clone();
    changed_context.plan.as_mut().expect("plan").updated_at = "2027-01-01T00:01:00Z".to_owned();
    let changed = WatcherStateView::from_context(&changed_context);
    assert!(matches!(
        changed.freshness(&intent),
        WatcherFreshness::Stale(_)
    ));
}

#[test]
fn covered_goal_area_is_satisfied_and_missing_area_is_stale() {
    let ctx = context();
    let area = goal_areas(ctx.goal.as_ref().expect("goal")).remove(0);
    let intent = watcher_intent(
        PLANNING_WATCHER_ID,
        &[(
            format!("planning-goal-uncovered:{}", area.id),
            "warn".to_owned(),
        )],
        "Add the onboarding area.",
        &ctx,
    );
    assert_eq!(intent.kind, WATCHER_KIND_GOAL_COVERAGE);
    let view = WatcherStateView::from_context(&ctx);
    assert!(matches!(
        view.freshness(&intent),
        WatcherFreshness::Satisfied(_)
    ));
    let mut mutated = intent.clone();
    mutated.target_id = "goal_area_missing".to_owned();
    assert!(matches!(
        view.freshness(&mutated),
        WatcherFreshness::Stale(_)
    ));
}

#[test]
fn freeform_prompts_dedupe_by_normalized_text_and_detect_state_change() {
    let ctx = context();
    let first = watcher_intent(PLANNING_WATCHER_ID, &[], "Fix the remaining warning", &ctx);
    let second = watcher_intent("custom", &[], "  fix   the remaining   warning ", &ctx);
    assert_eq!(first.kind, WATCHER_KIND_FREEFORM);
    assert_eq!(first.key, second.key);
    assert!(WatcherStateView::from_context(&ctx)
        .freshness(&first)
        .is_fresh());
    let mut changed = ctx;
    changed.plan.as_mut().expect("plan").patches[0].status = "done".to_owned();
    assert!(matches!(
        WatcherStateView::from_context(&changed).freshness(&first),
        WatcherFreshness::Stale(_)
    ));
}
