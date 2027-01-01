//! Regression: plan.upsert enforces Blueprint links and guidance teaches backfill.

use super::catalog;
use super::guidance::{native_guidance_for, ToolMode};
use super::tools::goal::GoalTool;
use fnscope_agent::{Tool, ToolCall};
use fnscope_store::{CreateSchemaOutcome, Store};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn temp_project() -> (PathBuf, Arc<Store>) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-plan-traceability-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("project dir");
    let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
    store
        .create_project(
            &dir,
            &fnscope_model::ProjectBlueprint {
                name: "demo".to_owned(),
                language: "Rust".to_owned(),
                framework: None,
                database: None,
                notes: None,
            },
        )
        .expect("project");
    (dir, store)
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: "call".to_owned(),
        name: name.to_owned(),
        args,
    }
}

#[test]
fn plan_upsert_tool_requires_links_for_done_when_blueprint_has_records() {
    let (root, store) = temp_project();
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
        .create_schema(
            &root,
            &fnscope_model::SchemaRecord {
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
    let tool = GoalTool::new("plan.upsert", &root, Arc::clone(&store));

    for status in ["planned", "in_progress"] {
        let saved = tool.execute(&call(
            "plan.upsert",
            json!({
                "title": format!("{status} plan"),
                "patches": [{ "id": "p1", "title": "Work", "status": status }]
            }),
        ));
        assert!(saved.ok, "{}", saved.summary);
    }

    let rejected = tool.execute(&call(
        "plan.upsert",
        json!({
            "title": "Unlinked done",
            "patches": [{ "id": "p1", "title": "Work", "status": "done" }]
        }),
    ));
    assert!(!rejected.ok);
    assert!(
        rejected.summary.contains("schemaIds"),
        "{}",
        rejected.summary
    );
    assert!(
        rejected.summary.contains("draftIds"),
        "{}",
        rejected.summary
    );
    assert!(
        rejected.summary.contains("blueprint.listSchemas"),
        "{}",
        rejected.summary
    );
    assert!(
        rejected.summary.contains("blueprint.listDrafts"),
        "{}",
        rejected.summary
    );
    assert!(
        rejected.summary.contains("before setting status: \"done\""),
        "{}",
        rejected.summary
    );

    let saved = tool.execute(&call(
        "plan.upsert",
        json!({
            "title": "Linked done",
            "patches": [{ "id": "p1", "title": "Work", "status": "done", "schemaIds": [schema.id] }]
        }),
    ));
    assert!(saved.ok, "{}", saved.summary);
}

#[test]
fn catalog_and_guidance_teach_done_patch_traceability_and_rescan_backfill() {
    let spec = catalog::tools()
        .into_iter()
        .find(|spec| spec.name == "plan.upsert")
        .expect("plan.upsert catalog spec");
    for needle in [
        "done",
        "schemaIds",
        "draftIds",
        "blueprint.listSchemas",
        "blueprint.listDrafts",
        "workspace.scanProject",
    ] {
        assert!(
            spec.description.contains(needle),
            "catalog description missing {needle}: {}",
            spec.description
        );
    }
    let mcp = native_guidance_for("build", false, ToolMode::Mcp);
    for needle in [
        "schemaIds",
        "draftIds",
        "workspace.scanProject",
        "blueprint.listSchemas",
        "plan.upsert",
    ] {
        assert!(mcp.contains(needle), "MCP guidance missing {needle}");
    }
    let skill = fnscope_model::default_skill();
    for needle in [
        "schemaIds",
        "draftIds",
        "workspace.scanProject",
        "plan.upsert",
    ] {
        assert!(
            skill.instructions.contains(needle),
            "skill missing {needle}"
        );
    }
    let strategy = fnscope_model::feature_pipeline_strategy();
    for needle in [
        "ISOLATION GATE",
        "agent-worktree feature",
        "GRILL",
        "PRD-TRD",
        "feature-pipeline-review",
    ] {
        assert!(
            strategy.instructions.contains(needle),
            "pipeline strategy missing {needle}"
        );
    }
    assert_eq!(strategy.routes.new_feature.skill, "feature-pipeline");
    assert_eq!(
        strategy.routes.new_feature.required_docs,
        vec!["GRILL".to_owned(), "PRD-TRD".to_owned(), "IMPL".to_owned()]
    );
    assert_eq!(strategy.routes.bug_or_gap.skill, "surgical-change");
    assert!(strategy.routes.bug_or_gap.sync_docs);
    assert!(strategy
        .supporting_skills
        .iter()
        .any(|skill| skill == "surgical-change"));
}
