//! Store-backed assembler tests: project/view targets, file dedupe, goals.

use std::sync::Arc;

use crate::assistant::ScreenSnapshot;
use fnscope_model::{ContextRef, FnGraph, FnRecord, ProjectBlueprint, ReturnShape, Step, StepKind};
use fnscope_store::Store;

use super::fixtures::{finish_with, snapshot, unique_name};
use super::{prepare, Assembled, PrepareInput, Prepared, MAX_INLINE_CONTEXT_CHARS};

struct Fixture {
    base: std::path::PathBuf,
    root: std::path::PathBuf,
    store: Arc<Store>,
    graph: FnGraph,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn fixture() -> Fixture {
    let base = std::env::temp_dir().join(unique_name("store"));
    let root = base.join("project");
    std::fs::create_dir_all(root.join("src")).expect("project root");
    std::fs::write(
        root.join("src/wallet.ts"),
        "export function topUp() {\n  return 1;\n}\nexport const extra = 4;\n",
    )
    .expect("fixture file");
    let store = Arc::new(Store::open(base.join("fnscope.db")).expect("store"));
    let blueprint = ProjectBlueprint {
        name: "Demo".to_owned(),
        language: "TypeScript".to_owned(),
        framework: None,
        database: None,
        notes: None,
    };
    store.create_project(&root, &blueprint).expect("project");
    let function = FnRecord {
        id: "fn_top_up".to_owned(),
        name: "topUp".to_owned(),
        module: "src".to_owned(),
        file_path: "src/wallet.ts".to_owned(),
        line: 1,
        ast_hash: format!("sha256:{}", "a".repeat(64)),
        description: "Adds credit.".to_owned(),
        source_code: "export function topUp() {\n  return 1;\n}".to_owned(),
        returns: ReturnShape {
            type_: "number".to_owned(),
            fields: Vec::new(),
        },
        steps: vec![Step {
            id: "step-1".to_owned(),
            kind: StepKind::Return,
            title: "Return 1".to_owned(),
            code: "return 1;".to_owned(),
            ..Step::default()
        }],
        ..FnRecord::default()
    };
    let graph = FnGraph {
        root_dir: root.to_string_lossy().into_owned(),
        functions: vec![function],
        ..FnGraph::default()
    };
    Fixture {
        base,
        root,
        store,
        graph,
    }
}

fn r(kind: &str, id: &str) -> ContextRef {
    ContextRef {
        kind: kind.to_owned(),
        id: id.to_owned(),
    }
}

fn prepare_fixture<'a>(
    fixture: &'a Fixture,
    fn_id: &'a str,
    refs: &'a [ContextRef],
    snapshot: Option<&'a ScreenSnapshot>,
    active_context: Option<&'a str>,
) -> Prepared {
    prepare(PrepareInput {
        graph: &fixture.graph,
        store: Some(&fixture.store),
        root: Some(fixture.root.as_path()),
        scope_label: "Demo",
        fn_id,
        include: &[],
        context_refs: refs,
        screen_snapshot: snapshot,
        active_context,
        workbench_context: None,
        focus: None,
        quoted_ranges: &[],
    })
    .expect("prepare must succeed")
}

#[test]
fn live_workbench_context_replaces_saved_workbench_summary() {
    let fixture = fixture();
    let endpoint = fnscope_store::ApiEndpoint {
        id: String::new(),
        name: "Rooms".to_owned(),
        request: fnscope_store::ApiRequestSpec {
            method: "GET".to_owned(),
            path: "/rooms".to_owned(),
            ..Default::default()
        },
        description: String::new(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    fixture
        .store
        .save_api_endpoint(&fixture.root, &endpoint)
        .expect("save endpoint");
    let with_live = prepare(PrepareInput {
        graph: &fixture.graph,
        store: Some(&fixture.store),
        root: Some(fixture.root.as_path()),
        scope_label: "Demo",
        fn_id: "",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: Some("API workbench live context: activeTab=endpoints"),
        focus: None,
        quoted_ranges: &[],
    })
    .expect("prepare live workbench");
    let live_assembled = finish(with_live);
    assert!(live_assembled
        .context
        .contains("API workbench live context"));
    assert!(!live_assembled
        .context
        .contains("API workbench saved records"));

    let without_live = prepare(PrepareInput {
        graph: &fixture.graph,
        store: Some(&fixture.store),
        root: Some(fixture.root.as_path()),
        scope_label: "Demo",
        fn_id: "",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: None,
        focus: None,
        quoted_ranges: &[],
    })
    .expect("prepare saved workbench");
    let saved_assembled = finish(without_live);
    assert!(saved_assembled
        .context
        .contains("API workbench saved records"));
    assert!(saved_assembled.context.contains("GET /rooms"));
}

fn finish(prepared: Prepared) -> Assembled {
    finish_with(
        prepared,
        None,
        None,
        &unique_name("store"),
        "store.md",
        MAX_INLINE_CONTEXT_CHARS,
    )
}

#[test]
fn project_and_view_targets_are_deduplicated_in_scope_and_function_turns() {
    let fixture = fixture();
    let snapshot = snapshot("project", "", None);
    let refs = [
        r("project", "first"),
        r("view", "map"),
        r("project", "second"),
    ];
    let assembled = finish(prepare_fixture(&fixture, "", &refs, Some(&snapshot), None));
    assert!(!assembled.context.contains("Context target: project"));
    assert!(!assembled.context.contains("Context target: view"));
    assert_eq!(
        assembled
            .summary
            .deduped
            .iter()
            .filter(|entry| entry.contains("project target (scope context already shown)"))
            .count(),
        2
    );
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("view target `map` (screen snapshot already shows the view)")));

    let refs = [r("view", "map"), r("project", "a"), r("project", "b")];
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &refs, None, None));
    assert_eq!(
        assembled.context.matches("Context target: project").count(),
        1,
        "the project scope index is emitted once"
    );
    assert!(assembled.context.contains("Context target: view `map`"));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("project target (scope index already shown)")));
}

#[test]
fn identical_context_targets_are_collapsed_and_reported_in_deduped() {
    let fixture = fixture();
    let refs = [r("view", "map"), r("view", "map")];
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &refs, None, None));
    assert_eq!(
        assembled
            .context
            .matches("Context target: view `map`")
            .count(),
        1
    );
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("context target `view:map` (duplicate target)")));
}

#[test]
fn file_target_skips_lines_already_shown_and_included_functions() {
    let fixture = fixture();
    let refs = [r("file", "src/wallet.ts")];
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &refs, None, None));
    assert!(assembled
        .context
        .contains("Context target: file `src/wallet.ts`"));
    assert!(assembled
        .context
        .contains("Functions in file: all included above."));
    assert!(assembled
        .context
        .contains("… [lines 1-3 already shown above]"));
    assert!(assembled.context.contains("export const extra = 4;"));
    assert_eq!(
        assembled
            .context
            .matches("export function topUp() {")
            .count(),
        1
    );
    assert!(assembled.summary.deduped.iter().any(
        |entry| entry.contains("file target src/wallet.ts function list (all included above)")
    ));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry
            .contains("file target src/wallet.ts source lines 1-3 (already shown above)")));

    // A scope-level turn already carries the scope index, so the file's
    // function list is omitted entirely.
    let assembled = finish(prepare_fixture(&fixture, "", &refs, None, None));
    assert!(assembled
        .context
        .contains("Functions in file: already listed in the scope function index above."));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("function list (scope index already lists them)")));
}

#[test]
fn file_boundary_with_file_target_skips_internal_symbols() {
    let fixture = fixture();
    let snapshot = snapshot("file", "src/wallet.ts", Some("src/wallet.ts"));
    let refs = [r("file", "src/wallet.ts")];
    let assembled = finish(prepare_fixture(
        &fixture,
        "fn_top_up",
        &refs,
        Some(&snapshot),
        None,
    ));
    assert!(assembled
        .context
        .contains("Active scope boundary: file `wallet.ts`"));
    assert!(assembled
        .context
        .contains("Internal symbols: already shown in the file target above."));
    assert!(!assembled.context.contains("Internal symbols:\n"));
    assert!(assembled.summary.deduped.iter().any(|entry| entry.contains(
        "scope boundary `wallet.ts` internal symbols (file target already shows the file)"
    )));
}

#[test]
fn goal_pointer_omits_lines_already_covered_by_goal_and_skill_targets() {
    let fixture = fixture();
    let goal = fixture
        .store
        .create_goal(
            &fixture.root,
            "Wallet goal",
            "Let guests top up credit",
            Vec::new(),
            "test",
        )
        .expect("goal");
    let skill = fixture
        .store
        .create_skill(
            &fixture.root,
            "Domain first",
            "entities first",
            "Plan entities then drafts",
        )
        .expect("skill");
    fixture
        .store
        .set_goal_state(&fixture.root, Some(&goal.id), Some(&skill.id))
        .expect("active goal and skill");

    let refs = [r("goal", &goal.id), r("skill", &skill.id)];
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &refs, None, None));
    assert!(assembled
        .context
        .contains("Context target: goal \"Wallet goal\""));
    assert!(assembled
        .context
        .contains("Context target: skill \"Domain first\""));
    assert!(assembled
        .context
        .contains("Goal workspace (project-scoped):"));
    assert!(!assembled.context.contains("- Goal file:"));
    assert!(!assembled.context.contains("- Active skill:"));
    assert!(assembled.context.contains("- Latest plan:"));
    assert!(assembled.context.contains("- Rules:"));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("goal pointer lines already covered by goal/skill targets")));

    // Only the goal target: the active-skill line stays.
    let refs = [r("goal", &goal.id)];
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &refs, None, None));
    assert!(!assembled.context.contains("- Goal file:"));
    assert!(assembled.context.contains("- Active skill:"));

    // No goal/skill target: the complete pointer stays and reports no dedupe.
    let assembled = finish(prepare_fixture(&fixture, "fn_top_up", &[], None, None));
    assert!(assembled.context.contains("- Goal file:"));
    assert!(assembled.context.contains("- Active skill:"));
    assert!(!assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("goal pointer lines")));
}
