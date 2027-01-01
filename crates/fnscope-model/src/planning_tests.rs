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
    assert_eq!(skills.len(), 16);
    assert!(skills.iter().all(|skill| skill.builtin && !skill.archived));
    assert!(crate::is_builtin_skill_id(PIPELINE_STRATEGY_ID));
    assert!(crate::is_builtin_skill_id(SURGICAL_STRATEGY_ID));
    for slug in [
        "agent-notify",
        "caveman",
        "cline-one",
        "drift",
        "execute-pack",
        "feature-pipeline-review",
        "grill-with-docs",
        "handoff",
        "opensrc",
        "plain-english-first",
        "say",
        "situation-awareness",
        "speechspark",
        "tdd",
    ] {
        assert!(crate::is_builtin_skill_id(slug), "{slug} must be builtin");
        assert_eq!(crate::builtin_skill(slug).expect(slug).id, slug);
    }
    assert_eq!(crate::builtin_skills().len(), 20);
    let pipeline = builtin_strategy(PIPELINE_STRATEGY_ID).unwrap();
    assert_eq!(pipeline.routes.new_feature.skill, PIPELINE_STRATEGY_ID);
    assert_eq!(
        pipeline.routes.new_feature.required_docs,
        vec!["GRILL".to_owned(), "PRD-TRD".to_owned(), "IMPL".to_owned()]
    );
    assert_eq!(pipeline.routes.bug_or_gap.skill, SURGICAL_STRATEGY_ID);
    assert!(pipeline.routes.bug_or_gap.sync_docs);
    assert_eq!(pipeline.source, "builtin");
}

fn markdown_body(bytes: &[u8]) -> String {
    let text = std::str::from_utf8(bytes).expect("utf8 skill");
    let rest = text
        .strip_prefix("---\n")
        .expect("frontmatter opener")
        .to_owned();
    let close = rest.find("\n---\n").expect("frontmatter closer");
    let body = rest[close + "\n---\n".len()..].to_owned();
    body.strip_prefix('\n').unwrap_or(&body).to_owned()
}

#[test]
fn bundled_skills_preserve_local_bodies_and_dependencies_resolve() {
    let skill_md = bundled_skill_file("feature-pipeline", "SKILL.md").expect("pipeline SKILL.md");
    assert_eq!(
        skill_md.len(),
        15_231,
        "local feature-pipeline SKILL.md bytes"
    );
    assert_eq!(
        bundled_skill_file("feature-pipeline", "PRD-TRD-FORMAT.md")
            .expect("PRD format")
            .len(),
        2_657
    );
    assert_eq!(
        bundled_skill_file("feature-pipeline", "IMPL-FORMAT.md")
            .expect("IMPL format")
            .len(),
        2_640
    );
    let pipeline = crate::builtin_skill(PIPELINE_STRATEGY_ID).expect("pipeline skill");
    assert_eq!(pipeline.instructions, markdown_body(skill_md));
    assert!(pipeline.instructions.starts_with("# Feature Pipeline"));
    assert!(pipeline.instructions.contains("ISOLATION GATE"));
    assert!(pipeline
        .instructions
        .contains("agent-worktree feature <slug>"));
    assert!(pipeline.instructions.ends_with("the source of truth."));
    assert!(pipeline.builtin && !pipeline.archived);
    assert_eq!(
        pipeline.description,
        feature_pipeline_strategy().description
    );

    let surgical_md = bundled_skill_file("surgical-change", "SKILL.md").expect("surgical SKILL.md");
    assert_eq!(
        surgical_md.len(),
        13_150,
        "local surgical-change SKILL.md bytes"
    );
    let surgical = crate::builtin_skill(SURGICAL_STRATEGY_ID).expect("surgical skill");
    assert_eq!(surgical.instructions, markdown_body(surgical_md));
    assert!(surgical.instructions.starts_with("# Surgical Change"));
    assert!(surgical.instructions.contains("agent-worktree fix <slug>"));
    assert_eq!(
        surgical.instructions,
        surgical_change_strategy().instructions
    );

    for (slug, file) in [
        ("feature-pipeline", "PRD-TRD-FORMAT.md"),
        ("feature-pipeline", "IMPL-FORMAT.md"),
        ("grill-with-docs", "CONTEXT-FORMAT.md"),
        ("grill-with-docs", "ADR-FORMAT.md"),
        ("agent-notify", "references/delivery-poke-format.md"),
        ("tdd", "tests.md"),
    ] {
        let bytes = bundled_skill_file(slug, file).unwrap_or_else(|| panic!("{slug}/{file}"));
        assert!(!bytes.is_empty(), "{slug}/{file}");
        assert_eq!(
            bundled_skill_records()
                .into_iter()
                .find(|item| item.id == slug)
                .expect("record")
                .instructions,
            markdown_body(bundled_skill_file(slug, "SKILL.md").expect("SKILL.md"))
        );
    }
    // Every local skill referenced by the two anchor skills resolves as builtin.
    for slug in [
        "agent-notify",
        "say",
        "speechspark",
        "grill-with-docs",
        "feature-pipeline-review",
        "caveman",
        "situation-awareness",
        "drift",
        "handoff",
        "tdd",
        "execute-pack",
        "opensrc",
        "cline-one",
        "plain-english-first",
    ] {
        assert!(crate::builtin_skill(slug).is_some(), "{slug}");
    }
}

#[test]
fn strategy_manifest_defaults_and_strict_validation() {
    let default = default_strategy_manifest();
    assert_eq!(default.id, DEFAULT_STRATEGY_MANIFEST_ID);
    assert_eq!(default.schema_version, 1);
    assert_eq!(default.routes.new_feature.skill, PIPELINE_STRATEGY_ID);
    assert_eq!(default.routes.bug_or_gap.skill, SURGICAL_STRATEGY_ID);
    assert!(default.validate().is_ok());
    let status = default_strategy_manifest_status();
    assert!(status.valid && status.source == "default" && !status.present);
    assert!(status.missing_skills.is_empty());

    let yaml = "\
schemaVersion: 1
id: team-flow
name: Team Flow
description: Custom pipeline
routes:
  new_feature:
    skill: feature-pipeline
    required_docs: [GRILL, PRD-TRD, IMPL]
  bug_or_gap:
    skill: surgical-change
    sync_docs: true
supporting_skills:
  - feature-pipeline
  - surgical-change
";
    let parsed = parse_strategy_manifest(yaml).expect("valid manifest");
    assert_eq!(parsed.id, "team-flow");
    assert!(parsed.routes.bug_or_gap.sync_docs);
    assert!(parsed.routes.new_feature.required_docs.len() == 3);
    let rendered = render_strategy_manifest(&parsed).expect("render");
    let round_trip = parse_strategy_manifest(&rendered).expect("round trip");
    assert_eq!(round_trip, parsed);
    let strategy = strategy_from_manifest(&parsed);
    assert_eq!(strategy.source, "project");
    assert_eq!(strategy.routes, parsed.routes);
    assert!(!strategy.builtin);

    for (bad, needle) in [
        ("schemaVersion: 2\nid: x\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n  bug_or_gap:\n    skill: surgical-change\n", "schemaVersion"),
        ("schemaVersion: 1\nid: Bad Id\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n  bug_or_gap:\n    skill: surgical-change\n", "id must be"),
        ("schemaVersion: 1\nid: x\nname: X\nunknown: true\n", "unknown field"),
        ("schemaVersion: 1\nid: x\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n    required_docs: [GRILL, SPEC]\n  bug_or_gap:\n    skill: surgical-change\n", "required_docs"),
        ("schemaVersion: 1\nid: x\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n", "bug_or_gap"),
        ("schemaVersion: 1\nid: x\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n  bug_or_gap:\n    skill: surgical-change\nsupporting_skills: [tdd, tdd]\n", "more than once"),
        ("schemaVersion: 1\nid: x\nname: X\nroutes:\n  new_feature:\n    skill: feature-pipeline\n    sync_docs: maybe\n  bug_or_gap:\n    skill: surgical-change\n", "invalid strategy manifest"),
    ] {
        let error = parse_strategy_manifest(bad).expect_err(needle);
        assert!(error.contains(needle), "{error} should contain {needle}");
    }
}
