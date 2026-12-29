//! Unit tests for explicit context-target resolution and its bounds.

use super::*;
use fnscope_model::{
    Annotation, DraftFnInput, DraftFnRecord, DraftFnStep, FnRecord, ProjectBlueprint, ReturnShape,
    SchemaField, SchemaRecord, Step, StepKind, TypeDefinition,
};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_project() -> (std::path::PathBuf, Arc<Store>, std::path::PathBuf, FnGraph) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("fnscope-context-refs-{stamp}"));
    let root = base.join("project");
    std::fs::create_dir_all(&root).expect("root");
    let store = Arc::new(Store::open(base.join("fnscope.db")).expect("store"));
    let blueprint = ProjectBlueprint {
        name: "Demo".to_owned(),
        language: "TypeScript".to_owned(),
        framework: None,
        database: None,
        notes: None,
    };
    store.create_project(&root, &blueprint).expect("project");
    let schema = store
        .create_schema(
            &root,
            &SchemaRecord {
                id: String::new(),
                name: "Wallet".to_owned(),
                description: Some("Stores guest credit.".to_owned()),
                fields: vec![SchemaField {
                    id: String::new(),
                    name: "id".to_owned(),
                    field_type: "uuid".to_owned(),
                    required: true,
                    constraints: Default::default(),
                }],
                relations: Vec::new(),
                origin: "authored".to_owned(),
                source_file: None,
            },
        )
        .expect("schema");
    assert!(matches!(
        schema,
        fnscope_store::CreateSchemaOutcome::Created(_)
    ));
    let draft = store
        .create_draft(
            &root,
            &DraftFnRecord {
                id: String::new(),
                kind: "function".to_owned(),
                name: "topUp".to_owned(),
                module: None,
                description: Some("Adds credit.".to_owned()),
                inputs: vec![DraftFnInput {
                    id: String::new(),
                    name: "walletId".to_owned(),
                    field_type: "uuid".to_owned(),
                    required: true,
                    default: None,
                }],
                steps: vec![DraftFnStep {
                    id: String::new(),
                    title: "Load wallet".to_owned(),
                    detail: String::new(),
                    code: String::new(),
                    language: String::new(),
                }],
                returns: "Wallet".to_owned(),
                errors: Vec::new(),
                edges: Vec::new(),
            },
        )
        .expect("draft");
    assert!(matches!(
        draft,
        fnscope_store::CreateDraftOutcome::Created(_)
    ));
    store
        .create_goal(
            &root,
            "Wallet goal",
            "Let guests top up credit",
            Vec::new(),
            "test",
        )
        .expect("goal");
    store
        .create_skill(
            &root,
            "Domain first",
            "entities first",
            "Plan entities then drafts",
        )
        .expect("skill");
    let function = FnRecord {
        id: "fn_top_up".to_owned(),
        name: "topUp".to_owned(),
        module: "src/wallet.ts".to_owned(),
        file_path: "src/wallet.ts".to_owned(),
        line: 1,
        ast_hash: format!("sha256:{}", "a".repeat(64)),
        steps: vec![Step {
            id: "step-1".to_owned(),
            kind: StepKind::Return,
            title: "Return wallet".to_owned(),
            ..Step::default()
        }],
        returns: ReturnShape {
            type_: "Wallet".to_owned(),
            fields: Vec::new(),
        },
        ..FnRecord::default()
    };
    let graph = FnGraph {
        root_dir: root.to_string_lossy().into_owned(),
        functions: vec![function],
        ..FnGraph::default()
    };
    (base, store, root, graph)
}

fn r(kind: &str, id: &str) -> ContextRef {
    ContextRef {
        kind: kind.to_owned(),
        id: id.to_owned(),
    }
}

#[test]
fn resolves_schema_draft_goal_skill_function_and_file_targets() {
    let (base, store, root, graph) = temp_project();
    let goal = store
        .goal_state(&root)
        .expect("state")
        .active_goal_id
        .expect("goal");
    let skill = store
        .list_skills(&root)
        .expect("skills")
        .into_iter()
        .find(|skill| !skill.builtin)
        .expect("custom skill");
    let schema_id = store.list_schemas(&root).expect("schemas")[0].id.clone();
    let draft_id = store.list_drafts(&root).expect("drafts")[0].id.clone();
    let definition = store
        .create_type(
            &root,
            &TypeDefinition {
                name: "Wallet".to_owned(),
                kind: "model".to_owned(),
                description: Some("Wallet domain model".to_owned()),
                fields: vec![SchemaField {
                    id: String::new(),
                    name: "balance".to_owned(),
                    field_type: "money".to_owned(),
                    required: true,
                    constraints: Default::default(),
                }],
                definition: "type Wallet = { id: string; balance: money }".to_owned(),
                ..TypeDefinition::default()
            },
        )
        .expect("type");

    let missing =
        resolve_context_refs(&store, &root, &graph, "Demo", &[r("schema", "sch_missing")])
            .expect_err("unknown schema must fail");
    assert!(missing.contains("unknown context target: schema:sch_missing"));

    let block = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[
            r("schema", &schema_id),
            r("draft", &draft_id),
            r("goal", &goal),
            r("skill", &skill.id),
        ],
    )
    .expect("resolved");
    assert!(block.contains("Mentioned context targets"));
    assert!(block.contains("schema \"Wallet\""));
    assert!(block.contains("Fields:\n- id: uuid (required)"));
    assert!(block.contains("Matching type/model: \"Wallet\""));
    assert!(block.contains("draft \"topUp\""));
    assert!(block.contains("Load wallet"));
    assert!(block.contains("goal \"Wallet goal\""));
    assert!(block.contains("skill \"Domain first\""));
    assert!(block.contains(".agents/skills/"));

    let function_block = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[
            r("function", "fn_top_up"),
            r("view", "node"),
            r("file", "src/wallet.ts"),
            r("project", ""),
        ],
    )
    .expect("function");
    assert!(function_block.contains("topUp"));
    assert!(function_block.contains("view `node`"));
    assert!(function_block.contains("file `src/wallet.ts`"));
    assert!(function_block.contains("Context target: project \"Demo\""));
    let type_block =
        resolve_context_refs(&store, &root, &graph, "Demo", &[r("model", &definition.id)])
            .expect("model alias resolves type");
    assert!(type_block.contains("Context target: model \"Wallet\""));
    assert!(type_block.contains("Wallet domain model"));
    assert!(type_block.contains("- balance: money (required)"));
    assert!(type_block.contains("type Wallet = { id: string; balance: money }"));
    assert!(type_block.contains("Matching Blueprint schema: \"Wallet\""));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn dedupes_duplicate_targets_before_applying_the_four_target_limit() {
    let (base, store, root, graph) = temp_project();
    let deduped = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[r("view", "node"), r("view", "node"), r("view", "story")],
    )
    .expect("duplicates do not count toward the limit");
    assert!(deduped.contains("view `node`"));
    assert!(deduped.contains("view `story`"));

    let five = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[
            r("project", ""),
            r("view", "node"),
            r("file", "src/wallet.ts"),
            r("function", "fn_top_up"),
            r("goal", ""),
        ],
    )
    .expect_err("five unique targets must fail");
    assert!(five.contains("at most 4"));

    let invalid_kind = resolve_context_refs(&store, &root, &graph, "Demo", &[r("widget", "x")])
        .expect_err("unknown kind must fail");
    assert!(invalid_kind.contains("unknown context target kind: widget"));

    // Five unique targets even with duplicates are still five unique.
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn rejects_traversal_and_deferred_type_targets() {
    let (base, store, root, graph) = temp_project();
    let traversal = resolve_context_refs(&store, &root, &graph, "Demo", &[r("file", "../secret")])
        .expect_err("traversal must fail");
    assert!(traversal.contains("invalid file context target"));
    let unknown_type = resolve_context_refs(&store, &root, &graph, "Demo", &[r("type", "missing")])
        .expect_err("unknown type must fail");
    assert!(unknown_type.contains("unknown context target: type:missing"));
    let model = resolve_context_refs(&store, &root, &graph, "Demo", &[r("model", "missing")])
        .expect_err("unknown model alias must report type");
    assert!(model.contains("unknown context target: type:missing"));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn resolves_explicit_files_without_clipping() {
    let (base, store, root, graph) = temp_project();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(root.join(name), "x".repeat(6_000)).expect("fixture file");
    }
    let block = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[r("file", "a.txt"), r("file", "b.txt"), r("file", "c.txt")],
    )
    .expect("resolved");
    assert!(!block.contains("[context truncated"));
    assert_eq!(block.matches(&"x".repeat(6_000)).count(), 3);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn annotation_context_shows_exact_counts_and_excludes_resolved_and_dismissed() {
    let (base, store, root, graph) = temp_project();
    let schema_id = store.list_schemas(&root).expect("schemas")[0].id.clone();
    let mut created = Vec::new();
    for index in 0..32 {
        let annotation = store
            .create_annotation(
                &root,
                &Annotation {
                    target_kind: "schema".to_owned(),
                    target_id: schema_id.clone(),
                    target_name: Some("Wallet".to_owned()),
                    title: format!("Annotation {index}"),
                    body: format!("Body {index}"),
                    ..Annotation::default()
                },
            )
            .expect("annotation");
        created.push(annotation);
    }
    for annotation in created.iter().skip(25).take(5) {
        store
            .set_annotation_status(&root, &annotation.id, "stale", None)
            .expect("stale");
    }
    let resolved = created[30].clone();
    store
        .set_annotation_status(&root, &resolved.id, "resolved", Some("user"))
        .expect("resolved");
    let dismissed = created[31].clone();
    store
        .set_annotation_status(&root, &dismissed.id, "dismissed", None)
        .expect("dismissed");

    let block = resolve_context_refs(&store, &root, &graph, "Demo", &[r("annotation", "all")])
        .expect("all open annotations");
    assert!(block.contains("annotation turn policy: read-only"));
    assert!(block.contains("30 open, 5 stale"));
    assert!(block.contains("Target schema \"Wallet\""));
    assert!(!block.contains("annotation list truncated"));
    assert!(!block.contains("Resolved by"));
    // No list clipper: every active annotation (including the oldest) is listed.
    for index in 0..30 {
        assert!(
            block.contains(&format!("Annotation {index}")),
            "missing Annotation {index}"
        );
    }
    assert!(
        !block.contains("Annotation 30"),
        "stale rows are not listed as active"
    );
    assert!(
        !block.contains("Annotation 31"),
        "dismissed/resolved rows are not listed"
    );

    store
        .set_annotation_status(&root, &created[5].id, "in_progress", None)
        .expect("in progress");
    let working = resolve_context_refs(&store, &root, &graph, "Demo", &[r("annotation", "all")])
        .expect("all open with working");
    assert!(working.contains("30 open, 5 stale, 1 in progress"));

    let specific = created[2].clone();
    store
        .add_annotation_reply(
            &root,
            &specific.id,
            "agent",
            "Add an index and keep Room unchanged.",
            "planned",
            None,
        )
        .expect("reply");
    let detail = resolve_context_refs(
        &store,
        &root,
        &graph,
        "Demo",
        &[r("annotation", &specific.id)],
    )
    .expect("specific annotation");
    assert!(detail.contains("Annotation [open] \"Annotation 2\""));
    assert!(detail.contains("Body 2"));
    assert!(detail.contains("agent [planned]: Add an index"));
    assert!(!detail.contains("Body 0"));
    assert!(!detail.contains("Body 29"));
    let _ = std::fs::remove_dir_all(base);
}
