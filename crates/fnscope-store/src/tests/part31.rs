//! Wave 4 worker profile registry, assignments, scorecards and leases (schema 41).

use super::*;

#[test]
fn builtin_worker_profiles_seed_and_custom_profiles_round_trip() {
    let dir = TestDir::new("worker-profiles");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let profiles = store.list_worker_profiles().expect("list profiles");
    assert_eq!(profiles.len(), 3, "three built-in specialist profiles");
    let review = store
        .get_worker_profile("review")
        .expect("get review")
        .expect("review profile");
    assert_eq!(review.id, crate::BUILTIN_WORKER_REVIEW);
    assert!(review.builtin);
    assert_eq!(review.subagent_type, "explore");
    assert_eq!(review.max_concurrent, 4);

    let created = store
        .create_worker_profile(&crate::WorkerProfile {
            id: String::new(),
            name: "Security Auditor".to_owned(),
            description: "Audit auth boundaries".to_owned(),
            instructions: "Focus on auth and secrets.".to_owned(),
            subagent_type: "explore".to_owned(),
            model: "test-model".to_owned(),
            thinking: "high".to_owned(),
            skills: vec!["builtin-default".to_owned()],
            allowed_tools: vec!["workspace.read_file".to_owned()],
            max_concurrent: 99,
            builtin: false,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .expect("create profile");
    assert!(created.id.starts_with("wprof_"));
    assert_eq!(created.max_concurrent, 16, "clamped to 16");
    assert_eq!(created.skills, vec!["builtin-default".to_owned()]);
    let by_name = store
        .get_worker_profile("Security Auditor")
        .expect("get by name")
        .expect("found");
    assert_eq!(by_name.id, created.id);

    let updated = store
        .update_worker_profile(
            &created.id,
            &crate::WorkerProfile {
                name: "Security Reviewer".to_owned(),
                max_concurrent: 2,
                skills: Vec::new(),
                ..created.clone()
            },
        )
        .expect("update profile")
        .expect("updated");
    assert_eq!(updated.name, "Security Reviewer");
    assert_eq!(updated.max_concurrent, 2);
    assert!(store
        .update_worker_profile(crate::BUILTIN_WORKER_REVIEW, &updated)
        .is_err());
    assert!(store
        .delete_worker_profile(crate::BUILTIN_WORKER_IMPLEMENT)
        .is_err());
    assert!(store.delete_worker_profile(&created.id).expect("delete"));
    assert!(store
        .get_worker_profile(&created.id)
        .expect("get deleted")
        .is_none());
}

#[test]
fn worker_leases_enforce_concurrency_and_release_on_all_and_startup() {
    let dir = TestDir::new("worker-leases");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = store
        .acquire_worker_lease("worker-1", "/project", 1)
        .expect("first lease");
    assert!(first.lease_key.starts_with("wlease_"));
    let error = store
        .acquire_worker_lease("worker-2", "/project", 1)
        .expect_err("cap reached");
    assert!(error.to_string().contains("concurrency limit"));
    assert_eq!(store.count_active_worker_leases().expect("count"), 1);
    assert!(store.release_worker_lease("worker-1").expect("release"));
    let second = store
        .acquire_worker_lease("worker-2", "/project", 1)
        .expect("second lease after release");
    assert_eq!(second.session_id, "worker-2");
    assert_eq!(store.release_all_worker_leases().expect("release all"), 1);
    assert_eq!(store.count_active_worker_leases().expect("count"), 0);
}

#[test]
fn worker_assignment_tracks_skill_mix_pause_and_scorecard() {
    let dir = TestDir::new("worker-scorecard");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let lease = store
        .acquire_worker_lease("w1", "/project", 4)
        .expect("lease");
    let skills = vec![
        crate::WorkerSkillSnapshot {
            id: "gskill_1".to_owned(),
            name: "Review".to_owned(),
            source: "global".to_owned(),
            instructions: "Check hazards.".to_owned(),
        },
        crate::WorkerSkillSnapshot {
            id: "skill_2".to_owned(),
            name: "Local".to_owned(),
            source: "project".to_owned(),
            instructions: "Use repo rules.".to_owned(),
        },
    ];
    let assignment = store
        .create_worker_assignment(
            "w1",
            "/project",
            crate::BUILTIN_WORKER_REVIEW,
            "Profile instructions",
            &["workspace.read_file".to_owned()],
            &skills,
            &lease.lease_key,
        )
        .expect("assignment");
    assert_eq!(assignment.skills.len(), 2);
    assert_eq!(assignment.status, "active");
    assert!(store.set_worker_paused("w1", true).expect("pause"));
    assert!(store.worker_is_paused("w1").expect("paused"));
    assert_eq!(
        store
            .get_worker_assignment("w1")
            .expect("get")
            .expect("row")
            .status,
        "paused"
    );
    assert!(store.set_worker_paused("w1", false).expect("resume"));
    assert!(store.begin_worker_turn("w1").expect("begin"));
    assert!(store
        .finish_worker_turn("w1", true, None, "idle")
        .expect("finish"));
    assert!(store.begin_worker_turn("w1").expect("begin 2"));
    assert!(store
        .finish_worker_turn("w1", false, Some("boom"), "failed")
        .expect("finish 2"));
    let final_assignment = store
        .get_worker_assignment("w1")
        .expect("get")
        .expect("row");
    assert_eq!(final_assignment.turns_started, 2);
    assert_eq!(final_assignment.turns_completed, 1);
    assert_eq!(final_assignment.failures, 1);
    assert_eq!(final_assignment.last_error.as_deref(), Some("boom"));
    assert_eq!(
        store
            .list_worker_assignments("/project")
            .expect("list")
            .len(),
        1
    );
}
