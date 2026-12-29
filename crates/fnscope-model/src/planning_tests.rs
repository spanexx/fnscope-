//! Unit tests for deterministic goal areas, quote validation and strategies.

use super::*;

fn sample_goal() -> GoalRecord {
    GoalRecord {
        id: "goal_1".to_owned(),
        title: "Hotel booking".to_owned(),
        intent:
            "Build the hotel backend:\n- Rooms, guests and reservations\n- Bearer auth for staff"
                .to_owned(),
        constraints: vec!["No overbooking".to_owned()],
        revision: 2,
        ..GoalRecord::default()
    }
}

#[test]
fn goal_areas_are_deterministic_and_cover_bullets_and_constraints() {
    let goal = sample_goal();
    let first = goal_areas(&goal);
    let second = goal_areas(&goal);
    assert_eq!(first, second);
    assert_eq!(first.len(), 3);
    assert_eq!(first[0].quote, "Rooms, guests and reservations");
    assert_eq!(first[1].quote, "Bearer auth for staff");
    assert_eq!(first[2].quote, "No overbooking");
    assert!(first.iter().all(|area| area.id.starts_with("goal_area_")));

    let headings = GoalRecord {
        intent: "# Data model\n# Auth".to_owned(),
        ..goal.clone()
    };
    let areas = goal_areas(&headings);
    assert_eq!(areas[0].quote, "Data model");
    assert_eq!(areas[1].quote, "Auth");
    assert_eq!(areas.last().unwrap().quote, "No overbooking");
}

#[test]
fn goal_quotes_validate_against_goal_and_area() {
    let goal = sample_goal();
    let good = GoalRef {
        quote: "rooms, guests and reservations".to_owned(),
        area_id: Some(goal_areas(&goal)[0].id.clone()),
    };
    assert!(goal_ref_error(&goal, &good).is_none());
    let missing = GoalRef {
        quote: "mobile app".to_owned(),
        area_id: None,
    };
    assert!(goal_ref_error(&goal, &missing)
        .unwrap()
        .contains("does not appear"));
    let wrong_area = GoalRef {
        quote: "No overbooking".to_owned(),
        area_id: Some(goal_areas(&goal)[0].id.clone()),
    };
    assert!(goal_ref_error(&goal, &wrong_area)
        .unwrap()
        .contains("does not belong"));
}

#[test]
fn goal_ref_accepts_string_or_object_and_reports_progress() {
    let from_string: GoalRef = serde_json::from_str("\"Rooms, guests and reservations\"").unwrap();
    assert_eq!(from_string.quote, "Rooms, guests and reservations");
    let from_object: GoalRef =
        serde_json::from_str(r#"{"quote":"No overbooking","areaId":"goal_area_x"}"#).unwrap();
    assert_eq!(from_object.area_id.as_deref(), Some("goal_area_x"));

    let goal = sample_goal();
    let areas = goal_areas(&goal);
    let plan = PlanRecord {
        id: "plan_1".to_owned(),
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
                    quote: "Bearer auth".to_owned(),
                    area_id: Some(areas[1].id.clone()),
                }],
                ..PlanPatch::default()
            },
        ],
        ..PlanRecord::default()
    };
    let progress = plan_progress(&goal, &plan);
    assert_eq!(progress.done_patches, 1);
    assert_eq!(progress.total_patches, 2);
    assert_eq!(progress.patch_percent, 50);
    assert_eq!(progress.covered_areas, 2);
    assert_eq!(progress.total_areas, 3);
    assert_eq!(progress.coverage_percent, 66);
}

#[test]
fn builtin_strategies_and_skills_include_pipeline_and_surgical() {
    let strategies = builtin_strategies();
    assert_eq!(strategies.len(), 2);
    assert_eq!(strategies[0].id, PIPELINE_STRATEGY_ID);
    assert_eq!(strategies[1].id, SURGICAL_STRATEGY_ID);
    assert!(strategies.iter().all(|item| item.builtin));
    assert_eq!(builtin_strategy("").unwrap().id, PIPELINE_STRATEGY_ID);
    assert!(is_builtin_strategy_id(SURGICAL_STRATEGY_ID));
    let skills = strategy_skills();
    assert_eq!(skills.len(), 2);
    assert!(skills.iter().all(|skill| skill.builtin));
    assert!(crate::is_builtin_skill_id(PIPELINE_STRATEGY_ID));
    assert!(crate::is_builtin_skill_id(SURGICAL_STRATEGY_ID));
}
