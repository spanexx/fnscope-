//! Blueprint traceability enforcement for plan patches.

use super::*;

#[test]
fn plan_done_patch_requires_stored_blueprint_links_when_records_exist() {
    let (_dir, store, root) = project_with_store("plan-links-required");
    store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "test",
        )
        .expect("goal");
    let schema = match store
        .create_schema(&root, &sample_schema())
        .expect("schema")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("duplicate schema"),
    };
    let draft = match store
        .create_draft(&root, &sample_draft(&schema.id))
        .expect("draft")
    {
        CreateDraftOutcome::Created(draft) => draft,
        CreateDraftOutcome::Duplicate => panic!("duplicate draft"),
    };

    for status in ["planned", "in_progress"] {
        store
            .save_plan(
                &root,
                &PlanRecord {
                    title: format!("{status} plan"),
                    patches: vec![PlanPatch {
                        id: "p1".to_owned(),
                        title: "Work".to_owned(),
                        status: status.to_owned(),
                        ..PlanPatch::default()
                    }],
                    ..PlanRecord::default()
                },
            )
            .expect("non-done patch may omit links");
    }

    let missing = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Done without links".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "Work".to_owned(),
                    status: "done".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect_err("done patch without links must fail");
    let message = format!("{missing}");
    assert!(message.contains("missing schemaIds"), "{message}");
    assert!(message.contains("draftIds"), "{message}");
    assert!(message.contains("blueprint.listSchemas"), "{message}");
    assert!(message.contains("blueprint.listDrafts"), "{message}");
    assert!(message.contains("sch_..."), "{message}");
    assert!(message.contains("dfn_..."), "{message}");
    assert!(
        message.contains("before setting status: \"done\""),
        "{message}"
    );

    let unknown = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Done with ghost ids".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "Work".to_owned(),
                    status: "done".to_owned(),
                    schema_ids: vec!["sch_missing".to_owned()],
                    draft_ids: vec!["dfn_missing".to_owned()],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect_err("unknown ids must fail");
    assert!(format!("{unknown}").contains("unknown schema: sch_missing"));

    let with_schema = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Done with schema".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "Work".to_owned(),
                    status: "done".to_owned(),
                    schema_ids: vec![schema.id.clone()],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("done patch with stored schema link succeeds");
    assert_eq!(with_schema.patches[0].schema_ids, vec![schema.id]);
    let with_draft = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Done with draft".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "Work".to_owned(),
                    status: "done".to_owned(),
                    draft_ids: vec![draft.id],
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("done patch with stored draft link succeeds");
    assert_eq!(with_draft.patches[0].draft_ids.len(), 1);
}

#[test]
fn plan_done_patch_may_omit_links_when_blueprint_is_empty() {
    let (_dir, store, root) = project_with_store("plan-links-empty");
    store
        .create_goal(&root, "Docs", "Write the README", Vec::new(), "test")
        .expect("goal");
    let saved = store
        .save_plan(
            &root,
            &PlanRecord {
                title: "Docs plan".to_owned(),
                patches: vec![PlanPatch {
                    id: "p1".to_owned(),
                    title: "README".to_owned(),
                    status: "done".to_owned(),
                    ..PlanPatch::default()
                }],
                ..PlanRecord::default()
            },
        )
        .expect("empty blueprint exempts done patches from links");
    assert!(saved.patches[0].schema_ids.is_empty());
    assert!(saved.patches[0].draft_ids.is_empty());
}
