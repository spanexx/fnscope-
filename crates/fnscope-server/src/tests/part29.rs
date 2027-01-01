use super::*;
use fnscope_model::{
    GoalRef, PlanPatch, PlanRecord, WatcherStateView, FLOW_WATCHER_ID, PLANNING_WATCHER_ID,
};
use std::path::Path;

fn seed_coordination_plan(store: &fnscope_store::Store, root: &str) -> String {
    let goal = store
        .create_goal(
            Path::new(root),
            "Hotel",
            "Build hotel backend:\n- Rooms and guests\n- Auth, RBAC and tenant isolation\n- Billing",
            vec![],
            "test",
        )
        .expect("goal");
    let areas = fnscope_model::goal_areas(&goal);
    let specs = [
        ("patch_1", "Architecture & Blueprint map"),
        ("patch_2", "Rooms and guests"),
        ("patch_3", "Auth, RBAC and tenant isolation"),
    ];
    let patches = specs
        .iter()
        .enumerate()
        .map(|(index, (id, title))| PlanPatch {
            id: (*id).to_owned(),
            title: (*title).to_owned(),
            status: "planned".to_owned(),
            goal_refs: vec![GoalRef {
                quote: areas[index].quote.clone(),
                area_id: Some(areas[index].id.clone()),
            }],
            ..PlanPatch::default()
        })
        .collect();
    store
        .save_plan(
            Path::new(root),
            &PlanRecord {
                id: "plan_coord".to_owned(),
                title: "Coordination plan".to_owned(),
                patches,
                ..PlanRecord::default()
            },
        )
        .expect("plan")
        .id
}

fn enable_auto(store: &fnscope_store::Store, scope_id: &str, watcher_id: &str, seconds: i64) {
    store
        .update_watcher_profile(
            watcher_id,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some("auto_continue"),
            Some(seconds),
            None,
            None,
        )
        .expect("auto profile");
    store
        .set_watcher_scope_enabled(scope_id, watcher_id, true)
        .expect("enable watcher");
}

#[tokio::test]
async fn watcher_coordinator_dedupes_flow_and_planning_patch_prompt() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
        Ok(
            json!({
                "verdict": "nudge",
                "rationale": "Patch 3 needs work",
                "nextPrompt": "Start patch 3 (Auth, RBAC and tenant isolation): author schemas.",
                "findings": [{
                    "key": "flow-patch-no-work:patch_3",
                    "severity": "warn",
                    "title": "Patch needs work",
                    "detail": "Author the patch schemas"
                }]
            })
            .to_string(),
        ),
        Ok(
            json!({
                "verdict": "nudge",
                "rationale": "Patch 3 goal refs",
                "nextPrompt": "Start patch 3 (Auth, RBAC and tenant isolation) from the blueprint; add quoted goalRefs.",
                "findings": []
            })
            .to_string(),
        ),
    ]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let store = state.registry.store().expect("store");
    let root = scope.project_root.clone().expect("root");
    seed_coordination_plan(&store, &root);
    enable_auto(&store, &scope_id, FLOW_WATCHER_ID, 300);
    enable_auto(&store, &scope_id, PLANNING_WATCHER_ID, 300);

    wake_watchers_after_final(&state, &scope, "Main turn sealed.").await;

    assert_eq!(
        calls.lock().expect("calls").len(),
        2,
        "both watcher wakes ran"
    );
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert_eq!(
        countdowns.len(),
        1,
        "one countdown for the shared patch intent"
    );
    assert!(countdowns.contains_key(FLOW_WATCHER_ID), "{countdowns:?}");
    assert_eq!(stops[PLANNING_WATCHER_ID].reason, "deduped");
    assert!(stops[PLANNING_WATCHER_ID]
        .message
        .contains("fnscope implementation-flow supervisor"));
    let claims = store.list_watcher_claims(&scope_id, 20).expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].intent_key, "patch:plan_coord:patch_3");
    assert_eq!(claims[0].source_watcher_id, FLOW_WATCHER_ID);
    assert_eq!(claims[0].status, "scheduled");
    let (status, board) = get_json(app, &format!("/api/scopes/{scope_id}/watcher-board")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(board["activeCount"], 1);
    assert_eq!(board["claims"][0]["intentKey"], "patch:plan_coord:patch_3");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_claim_is_skipped_when_patch_completed_before_dispatch() {
    let (assistant, _replies, calls) = ScriptedAssistant::new(vec![Ok(json!({
        "verdict": "nudge",
        "rationale": "Patch 1 needs work",
        "nextPrompt": "Start patch 1 (Architecture & Blueprint map): author the map.",
        "findings": [{
            "key": "flow-patch-no-work:patch_1",
            "severity": "warn",
            "title": "Patch needs work",
            "detail": "Author the map"
        }]
    })
    .to_string())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope").clone();
    let store = state.registry.store().expect("store");
    let root = scope.project_root.clone().expect("root");
    seed_coordination_plan(&store, &root);
    enable_auto(&store, &scope_id, FLOW_WATCHER_ID, 300);

    wake_watchers_after_final(&state, &scope, "Main turn sealed.").await;
    assert_eq!(calls.lock().expect("calls").len(), 1);
    let claims = store.list_watcher_claims(&scope_id, 20).expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].status, "scheduled");
    let meta = watchers::claim_meta(&claims[0]);

    let schema_ids = store
        .list_schemas(Path::new(&root))
        .unwrap_or_default()
        .into_iter()
        .map(|schema| schema.id)
        .take(1)
        .collect::<Vec<_>>();
    let draft_ids = if schema_ids.is_empty() {
        store
            .list_drafts(Path::new(&root))
            .unwrap_or_default()
            .into_iter()
            .map(|draft| draft.id)
            .take(1)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut plan = store
        .list_plans(Path::new(&root))
        .expect("plans")
        .into_iter()
        .find(|plan| plan.id == "plan_coord")
        .expect("plan");
    plan.patches[0].status = "done".to_owned();
    plan.patches[0].schema_ids = schema_ids;
    plan.patches[0].draft_ids = draft_ids;
    store
        .save_plan(Path::new(&root), &plan)
        .expect("complete patch");

    dispatch_watcher_auto_continue_claimed(
        &state,
        &scope_id,
        FLOW_WATCHER_ID,
        "Start patch 1 (Architecture & Blueprint map): author the map.",
        &meta,
    )
    .await;

    assert_eq!(
        calls.lock().expect("calls").len(),
        1,
        "no assistant turn runs for an already-done patch"
    );
    let (_, stops) = state.watcher_presence.snapshot(&scope_id);
    assert_eq!(stops[FLOW_WATCHER_ID].reason, "satisfied");
    assert!(stops[FLOW_WATCHER_ID].message.contains("already done"));
    let after = store.list_watcher_claims(&scope_id, 20).expect("claims");
    assert_eq!(after[0].status, "superseded");
    assert!(after[0]
        .outcome
        .as_deref()
        .unwrap_or("")
        .contains("already done"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn watcher_claim_board_dedupes_fences_and_releases_project_lease() {
    let (state, _root, dir) = assistant_store_state(None);
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope");
    let store = state.registry.store().expect("store");
    let root = scope.project_root.clone().expect("root");
    seed_coordination_plan(&store, &root);
    let context = store.goal_context(Path::new(&root)).expect("context");
    let view = WatcherStateView::from_context(&context);
    let intent_a = fnscope_model::watcher_intent(
        FLOW_WATCHER_ID,
        &[],
        "Start patch 1 (Architecture & Blueprint map)",
        &context,
    );
    let intent_b = fnscope_model::watcher_intent(
        FLOW_WATCHER_ID,
        &[],
        "Start patch 2 (Rooms and guests)",
        &context,
    );
    assert!(view.freshness(&intent_a).is_fresh());
    let claim_a = match store
        .propose_watcher_claim(&scope_id, &intent_a)
        .expect("propose a")
    {
        fnscope_store::WatcherClaimProposal::Proposed(claim) => claim,
        other => panic!("expected proposal, got {other:?}"),
    };
    let duplicate = store
        .propose_watcher_claim(&scope_id, &intent_a)
        .expect("propose duplicate");
    assert!(matches!(
        duplicate,
        fnscope_store::WatcherClaimProposal::Duplicate(owner) if owner.claim_id == claim_a.claim_id
    ));
    let claim_a = store
        .schedule_watcher_claim(&scope_id, &claim_a.claim_id, 300)
        .expect("schedule a");
    let claim_b = match store
        .propose_watcher_claim(&scope_id, &intent_b)
        .expect("propose b")
    {
        fnscope_store::WatcherClaimProposal::Proposed(claim) => claim,
        other => panic!("expected proposal, got {other:?}"),
    };
    let claim_b = store
        .schedule_watcher_claim(&scope_id, &claim_b.claim_id, 300)
        .expect("schedule b");

    let dispatched_a = store
        .claim_watcher_dispatch(&scope_id, &claim_a.claim_id, claim_a.generation)
        .expect("dispatch a")
        .expect("a owns project lease");
    assert!(!store
        .mark_watcher_claim_running(&scope_id, &claim_a.claim_id, claim_a.generation + 1, None)
        .expect("wrong generation"));
    assert!(store
        .mark_watcher_claim_running(
            &scope_id,
            &claim_a.claim_id,
            claim_a.generation,
            Some("trn_test")
        )
        .expect("mark running"));
    assert!(store
        .claim_watcher_dispatch(&scope_id, &claim_b.claim_id, claim_b.generation)
        .expect("dispatch b while busy")
        .is_none());
    assert!(!store
        .complete_watcher_claim(
            &scope_id,
            &dispatched_a.claim_id,
            dispatched_a.generation + 1,
            "done",
            "wrong generation",
        )
        .expect("fenced complete"));
    assert!(store
        .complete_watcher_claim(
            &scope_id,
            &dispatched_a.claim_id,
            dispatched_a.generation,
            "done",
            "completed",
        )
        .expect("complete a"));
    assert!(store
        .claim_watcher_dispatch(&scope_id, &claim_b.claim_id, claim_b.generation)
        .expect("dispatch b after release")
        .is_some());

    let claim_c = match store
        .propose_watcher_claim(&scope_id, &intent_a)
        .expect("propose c")
    {
        fnscope_store::WatcherClaimProposal::Proposed(claim) => claim,
        other => panic!("expected proposal after completion, got {other:?}"),
    };
    let _ = store
        .schedule_watcher_claim(&scope_id, &claim_c.claim_id, 300)
        .expect("schedule c");
    let expired = store
        .expire_all_active_watcher_claims("server restarted before dispatch")
        .expect("expire");
    assert!(expired.len() >= 2, "active claims expired on restart");
    let claims = store.list_watcher_claims(&scope_id, 20).expect("claims");
    assert!(claims
        .iter()
        .filter(|claim| claim.claim_id == claim_c.claim_id || claim.claim_id == claim_b.claim_id)
        .all(|claim| claim.status == "expired"));

    let _ = std::fs::remove_dir_all(&dir);
}
