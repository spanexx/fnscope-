//! Shared fixtures for assistant-context unit tests.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::assistant::ScreenSnapshot;
use fnscope_model::{FnGraph, FnRecord, Parameter, ReturnShape, Step, StepKind};

use super::{prepare, Assembled, FinishInput, PrepareInput, Prepared, QuotedFileRange};

/// Two-function demo graph: `caller` calls the selected `target`.
pub(super) fn graph() -> FnGraph {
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

/// A typed screen snapshot whose scope duplicates `kind`/`path` and whose
/// selection ids are mirrored at the top level (both canonicalized server-side).
pub(super) fn snapshot(level: &str, id: &str, file: Option<&str>) -> ScreenSnapshot {
    serde_json::from_value(serde_json::json!({
        "view": "map",
        "theme": "paper",
        "inspectorOpen": false,
        "hasBlueprint": false,
        "scope": {
            "level": level,
            "kind": level,
            "id": id,
            "name": id,
            "file": file,
            "path": file
        },
        "selection": {
            "nodeIds": [],
            "edgeIds": [],
            "draftSelectedIds": ["dfn_a"],
            "schemaSelectedIds": ["sch_a"]
        },
        "draftSelectedIds": ["dfn_a"],
        "schemaSelectedIds": ["sch_a"],
        "panels": {
            "assistant": { "open": true, "mode": "docked" },
            "terminal": { "open": false, "mode": "docked" },
            "inspector": { "open": false, "mode": "docked" },
            "diff": { "open": false, "mode": "docked" },
            "breadcrumbs": { "open": false, "mode": "docked" }
        },
        "terminal": { "open": false, "tab": "pty", "sessionId": null },
        "invokeMode": "simulate"
    }))
    .expect("valid screen snapshot fixture")
}

/// Prepare input without a store or explicit targets.
pub(super) fn prepare_basic(
    graph: &FnGraph,
    fn_id: &str,
    quoted_ranges: &[QuotedFileRange],
    screen_snapshot: Option<&ScreenSnapshot>,
    active_context: Option<&str>,
    focus: Option<&str>,
) -> Prepared {
    prepare(PrepareInput {
        graph,
        store: None,
        root: None,
        scope_label: "Demo",
        fn_id,
        include: &[],
        context_refs: &[],
        screen_snapshot,
        active_context,
        workbench_context: None,
        focus,
        quoted_ranges,
    })
    .expect("prepare must succeed")
}

/// Finish prepared input with the standard max inline budget unless overridden.
pub(super) fn finish_with(
    prepared: Prepared,
    reply: Option<&str>,
    terminal_digest: Option<&str>,
    spill_scope: &str,
    spill_file: &str,
    max_inline_chars: usize,
) -> Assembled {
    prepared.finish(FinishInput {
        reply_excerpt: reply,
        terminal_digest,
        spill_scope,
        spill_file,
        max_inline_chars,
    })
}

/// Process-unique name for a temp spill scope or file.
pub(super) fn unique_name(tag: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("ctx-test-{tag}-{}-{nanos}", std::process::id())
}

/// Removes a test spill scope folder; missing folders are fine.
pub(super) fn cleanup_spill(scope: &str) {
    let _ = fnscope_agent::spill::remove_scope_dir(scope);
}
