//! Unit tests for the context module; the fixture travels with the code it proves.

use super::*;
use fnscope_model::{FnGraph, FnRecord, Parameter, ReturnShape, Step, StepKind};

fn graph() -> FnGraph {
    let caller = FnRecord {
        id: "caller".to_owned(),
        name: "caller".to_owned(),
        module: "src".to_owned(),
        file_path: "src/caller.ts".to_owned(),
        line: 1,
        ast_hash: format!("sha256:{}", "a".repeat(64)),
        description: "Calls the selected function.".to_owned(),
        source_code: "export function caller() { return target(1); }".to_owned(),
        returns: ReturnShape {
            type_: "number".to_owned(),
            fields: Vec::new(),
        },
        steps: vec![Step {
            input_ids: Vec::new(),
            id: "step-1".to_owned(),
            kind: StepKind::Call,
            calls_fn_id: Some("target".to_owned()),
            title: "Call target".to_owned(),
            code: "target(1)".to_owned(),
            inputs: vec!["1".to_owned()],
            output: "result".to_owned(),
            detail: String::new(),
            line: None,
            end_line: None,
            code_hash: None,
        }],
        ..Default::default()
    };
    let target = FnRecord {
        id: "target".to_owned(),
        name: "target".to_owned(),
        module: "src".to_owned(),
        file_path: "src/target.ts".to_owned(),
        line: 10,
        ast_hash: format!("sha256:{}", "b".repeat(64)),
        description: "The selected function.".to_owned(),
        source_code: "export function target(x: number): number { return x + 1; }".to_owned(),
        parameters: vec![Parameter {
            input_id: String::new(),
            name: "x".to_owned(),
            type_: "number".to_owned(),
            required: true,
            default_value: None,
            description: String::new(),
        }],
        returns: ReturnShape {
            type_: "number".to_owned(),
            fields: Vec::new(),
        },
        called_by: vec![fnscope_model::CallerRef {
            fn_id: Some("caller".to_owned()),
            name: "caller".to_owned(),
            module: "src".to_owned(),
            call_site: "src/caller.ts:1".to_owned(),
        }],
        steps: vec![Step {
            input_ids: Vec::new(),
            id: "step-1".to_owned(),
            kind: StepKind::Return,
            calls_fn_id: None,
            title: "Return x + 1".to_owned(),
            code: "return x + 1;".to_owned(),
            inputs: vec!["x".to_owned()],
            output: "number".to_owned(),
            detail: String::new(),
            line: None,
            end_line: None,
            code_hash: None,
        }],
        ..Default::default()
    };
    FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-03T00:00:00Z".to_owned(),
        root_dir: "demo".to_owned(),
        functions: vec![caller, target],
    }
}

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
fn source_is_trimmed_for_huge_functions() {
    let mut graph = graph();
    graph.functions[1].source_code = "x".repeat(MAX_SOURCE_CHARS + 100);
    let (prompt, summary) = build_context(&graph, "Demo", "target", &[]).expect("context");
    assert!(summary.source_truncated);
    assert!(prompt.contains("[source trimmed]"));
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
