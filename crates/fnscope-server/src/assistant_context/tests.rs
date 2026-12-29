//! Unit tests for the context module; the fixture travels with the code it proves.

use super::fixtures::graph;
use super::*;

#[test]
fn context_always_includes_source_and_immediate_callers() {
    let (prompt, summary) = build_context(&graph(), "Demo", "target", &[]).expect("context");
    assert!(prompt.contains("export function target"));
    assert!(prompt.contains("Callers (colors):"));
    assert!(prompt.contains("caller"));
    assert_eq!(summary.callers, 1);
    assert_eq!(summary.callees, 0);
    assert!(summary.source_included);
    assert!(!summary.source_truncated);
}

#[test]
fn context_does_not_leak_unrelated_functions() {
    let (prompt, _) = build_context(&graph(), "Demo", "target", &[]).expect("context");
    assert!(!prompt.contains("src/caller.ts") || !prompt.contains("return target(1)"));
    // Caller source is metadata-only by default.
    assert!(!prompt.contains("export function caller"));
}

#[test]
fn requested_neighbour_is_added_only_when_direct() {
    let (prompt, summary) =
        build_context(&graph(), "Demo", "target", &["caller".to_owned()]).expect("context");
    assert!(prompt.contains("Requested neighbour records"));
    assert!(prompt.contains("export function caller"));
    assert_eq!(summary.included, 1);
}

#[test]
fn huge_function_source_is_complete_and_never_trimmed() {
    let mut graph = graph();
    let huge = "x".repeat(20_000);
    graph.functions[1].source_code = huge.clone();
    let (prompt, summary) = build_context(&graph, "Demo", "target", &[]).expect("context");
    assert!(!summary.source_truncated);
    assert!(!prompt.contains("[source trimmed]"));
    assert!(prompt.contains(&huge));
}

#[test]
fn scope_context_counts_functions_and_files() {
    let graph = graph();
    let (prompt, summary) = build_scope_context(&graph, "project");
    assert!(prompt.contains("Scope: project"));
    assert!(prompt.contains("Function index"));
    assert!(summary.scope_only);
    assert_eq!(summary.fn_id, "");
    assert_eq!(summary.name, "project");
    assert!(!summary.source_included);
}

#[test]
fn step_code_already_in_source_is_not_repeated() {
    let (prompt, _) = build_context(&graph(), "Demo", "target", &[]).expect("context");
    assert!(prompt.contains("1. [return] Return x + 1 (step-1)"));
    assert!(!prompt.contains("   code: return x + 1;"));
    let mut changed = graph();
    changed.functions[1].source_code =
        "export function target(x: number): number { return 0; }".to_owned();
    let (prompt, _) = build_context(&changed, "Demo", "target", &[]).expect("context");
    assert!(prompt.contains("   code: return x + 1;"));
}
