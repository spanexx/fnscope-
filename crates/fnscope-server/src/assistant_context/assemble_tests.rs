//! Pure assembler tests: quotes, snapshot/boundary dedupe, budget and spill.

use super::fixtures::{cleanup_spill, finish_with, graph, prepare_basic, snapshot, unique_name};
use super::*;

fn quote(path: &str, start_line: usize, end_line: usize, text: &str) -> QuotedFileRange {
    QuotedFileRange {
        id: format!("{path}:{start_line}-{end_line}"),
        path: path.to_owned(),
        start_line,
        end_line,
        text: text.to_owned(),
        comment: String::new(),
    }
}

fn finish_plain(prepared: Prepared) -> Assembled {
    finish_with(
        prepared,
        None,
        None,
        &unique_name("unused"),
        "none.md",
        MAX_INLINE_CONTEXT_CHARS,
    )
}

#[test]
fn quote_covered_by_selected_source_is_suppressed_and_reported() {
    let graph = graph();
    let source_line = "export function target(x: number): number { return x + 1; }";
    let quoted = [quote("src/target.ts", 10, 10, source_line)];
    let assembled = finish_plain(prepare_basic(&graph, "target", &quoted, None, None, None));
    assert_eq!(
        assembled.context.matches(source_line).count(),
        1,
        "the source line appears exactly once"
    );
    assert!(assembled
        .context
        .contains("Quoted file range attached by the user: `src/target.ts` lines 10"));
    assert!(assembled
        .context
        .contains("quote text suppressed as a duplicate"));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("quoted `src/target.ts` lines 10 (already shown verbatim)")));
}

#[test]
fn partial_quote_keeps_uncovered_lines_and_unsaved_edits_are_never_suppressed() {
    let graph = graph();
    let original = "export function target(x: number): number { return x + 1; }";
    let edited = [quote(
        "src/target.ts",
        10,
        10,
        "export function target(x: number): number { return x + 2; }",
    )];
    let assembled = finish_plain(prepare_basic(&graph, "target", &edited, None, None, None));
    assert!(assembled.context.contains("return x + 2;"));
    assert!(assembled.context.contains(original));
    assert!(!assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("already shown verbatim")));

    let partial_text = format!("{original}\nconst extra = 2;");
    let partial = [quote("src/target.ts", 10, 11, &partial_text)];
    let assembled = finish_plain(prepare_basic(&graph, "target", &partial, None, None, None));
    assert!(assembled
        .context
        .contains("… [lines 10 already shown verbatim]"));
    assert!(assembled.context.contains("const extra = 2;"));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("quoted `src/target.ts` lines 10 (already shown verbatim)")));
}

#[test]
fn overlapping_quotes_yield_to_the_earlier_quote_and_duplicates_drop() {
    let graph = graph();
    let quotes = [
        quote("src/notes.ts", 1, 2, "alpha\nbeta"),
        quote("src/notes.ts", 2, 3, "beta\ngamma"),
        quote("src/notes.ts", 2, 3, "beta\ngamma"),
    ];
    let assembled = finish_plain(prepare_basic(&graph, "target", &quotes, None, None, None));
    assert!(assembled.context.contains("alpha\nbeta"));
    assert!(assembled
        .context
        .contains("… [lines 2 already shown verbatim]"));
    assert!(assembled.context.contains("\ngamma"));
    assert_eq!(
        assembled
            .context
            .matches("Quoted file range attached by the user: `src/notes.ts` lines 2-3")
            .count(),
        1,
        "duplicate quote is dropped"
    );
    let first = assembled
        .context
        .find("`src/notes.ts` lines 1-2")
        .expect("first quote");
    let second = assembled
        .context
        .find("`src/notes.ts` lines 2-3")
        .expect("second quote");
    assert!(first < second);
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("quoted `src/notes.ts` lines 2 (already shown verbatim)")));
    assert!(assembled
        .summary
        .deduped
        .iter()
        .any(|entry| entry.contains("quoted `src/notes.ts` lines 2-3 (duplicate quote)")));
}

#[test]
fn snapshot_canonicalizes_duplicate_fields_and_collapses_active_context() {
    let graph = graph();
    let snapshot = snapshot("function", "target", Some("src/target.ts"));
    let active = Some(
        r#"Active context: {"activeView":"map","openDrawer":{"kind":"assistant"},"selected":{"kind":"function","id":"target"}}"#,
    );
    let assembled = finish_plain(prepare_basic(
        &graph,
        "target",
        &[],
        Some(&snapshot),
        active,
        None,
    ));
    let marker = "Screen snapshot:\n";
    let start = assembled.context.find(marker).expect("snapshot block") + marker.len();
    let json_end = assembled.context[start..]
        .find("\n\n")
        .map(|offset| start + offset)
        .unwrap_or(assembled.context.len());
    let parsed: serde_json::Value =
        serde_json::from_str(assembled.context[start..json_end].trim()).expect("snapshot json");
    let object = parsed.as_object().expect("snapshot object");
    assert!(!object.contains_key("draftSelectedIds"));
    assert!(!object.contains_key("schemaSelectedIds"));
    let scope = object
        .get("scope")
        .and_then(serde_json::Value::as_object)
        .expect("scope object");
    assert!(!scope.contains_key("kind"));
    assert!(!scope.contains_key("path"));
    assert_eq!(
        object
            .get("openDrawer")
            .and_then(|value| value.get("kind"))
            .and_then(serde_json::Value::as_str),
        Some("assistant")
    );
    assert_eq!(
        parsed
            .pointer("/selection/draftSelectedIds/0")
            .and_then(serde_json::Value::as_str),
        Some("dfn_a")
    );
    assert!(!assembled.context.contains("Screen context:"));
    assert!(!assembled.context.contains("unstructured"));
    for needle in [
        "snapshot draftSelectedIds (duplicate inside selection)",
        "snapshot schemaSelectedIds (duplicate inside selection)",
        "snapshot scope.kind (same as level)",
        "snapshot scope.path (same as file)",
        "active context (collapsed into the screen snapshot",
        "scope boundary `target`",
    ] {
        assert!(
            assembled
                .summary
                .deduped
                .iter()
                .any(|entry| entry.contains(needle)),
            "missing dedupe note: {needle}; deduped={:?}",
            assembled.summary.deduped
        );
    }
    assert!(!assembled.context.contains("Active scope boundary"));
}

#[test]
fn active_context_stays_a_screen_section_without_snapshot_or_when_unstructured() {
    let graph = graph();
    let assembled = finish_plain(prepare_basic(
        &graph,
        "target",
        &[],
        None,
        Some("Active context: {\"activeView\":\"map\"}"),
        None,
    ));
    assert!(assembled
        .context
        .contains("Screen context:\nActive context: {\"activeView\":\"map\"}"));
    assert!(assembled.summary.deduped.is_empty());

    let snapshot = snapshot("function", "target", Some("src/target.ts"));
    let assembled = finish_plain(prepare_basic(
        &graph,
        "target",
        &[],
        Some(&snapshot),
        Some("plain unstructured note"),
        None,
    ));
    assert!(assembled
        .context
        .contains("Screen context:\nplain unstructured note"));
    assert!(assembled.context.contains("Screen snapshot:"));
}

#[test]
fn priority_order_inline_budget_and_spill_round_trip() {
    let mut graph = graph();
    let huge = "x".repeat(45_000);
    graph.functions[1].source_code = huge.clone();
    let scope = unique_name("spill");
    let quote_text = "quote line one\nquote line two";
    let quoted = [quote("src/notes.ts", 1, 2, quote_text)];
    let snapshot = snapshot("function", "target", Some("src/target.ts"));
    let prepared = prepare_basic(
        &graph,
        "target",
        &quoted,
        Some(&snapshot),
        None,
        Some("focus note text"),
    );
    let assembled = finish_with(
        prepared,
        Some("replied message excerpt text"),
        Some("terminal tail text"),
        &scope,
        "context-test.md",
        MAX_INLINE_CONTEXT_CHARS,
    );
    let summary = &assembled.summary;
    assert!(summary.source_truncated);
    assert_eq!(
        summary.omitted_inline,
        vec![
            "selected function `target`".to_owned(),
            "screen snapshot".to_owned(),
            "terminal digest".to_owned(),
        ]
    );
    let spill = summary.spilled.as_ref().expect("spill summary");
    assert!(
        spill.path.ends_with("context-test.md"),
        "path {}",
        spill.path
    );
    assert!(spill.chars > MAX_INLINE_CONTEXT_CHARS);
    assert!(spill.lines > 10);
    let spill_body = std::fs::read_to_string(&spill.path).expect("spill file readable");
    assert_eq!(spill_body.matches(&huge).count(), 1);
    assert!(spill_body.contains("Context spill — complete assembled context for scope \"Demo\""));
    assert!(spill_body.contains("- line "));
    assert!(spill_body.contains("## [1] "));
    assert!(spill_body.contains("selected function `target`"));
    let context = &assembled.context;
    assert!(context.starts_with("CONTEXT SPILL —"));
    assert!(context.contains(&spill.path));
    assert!(context.contains("workspace.read_file { path: \""));
    assert!(context.contains("workspace.delete_temp_file"));
    assert!(context.chars().count() <= MAX_INLINE_CONTEXT_CHARS);
    assert!(context.contains(quote_text));
    assert!(context.contains("focus note text"));
    assert!(context.contains("replied message excerpt text"));
    assert!(context.contains("…[continued in the context spill]"));
    assert!(!context.contains("terminal tail text"));
    let quote_pos = context
        .find("Quoted file range attached by the user: `src/notes.ts` lines 1-2")
        .expect("quote inline");
    let focus_pos = context.find("focus note text").expect("focus inline");
    let reply_pos = context
        .find("replied message excerpt text")
        .expect("reply inline");
    let selected_pos = context.find("Selected function:").expect("selected inline");
    assert!(quote_pos < focus_pos && focus_pos < reply_pos && reply_pos < selected_pos);
    cleanup_spill(&scope);
}

#[test]
fn fitting_context_writes_no_spill() {
    let graph = graph();
    let scope = unique_name("nospill");
    let assembled = finish_with(
        prepare_basic(&graph, "target", &[], None, None, None),
        None,
        None,
        &scope,
        "none.md",
        MAX_INLINE_CONTEXT_CHARS,
    );
    assert!(assembled.summary.spilled.is_none());
    assert!(assembled.summary.omitted_inline.is_empty());
    assert!(!assembled.context.contains("CONTEXT SPILL"));
    assert!(!fnscope_agent::spill::scope_dir(&scope)
        .join("none.md")
        .exists());
    assert!(!assembled.summary.source_truncated);
    cleanup_spill(&scope);
}

#[test]
fn lower_priority_spill_keeps_the_selected_source_complete_inline() {
    let graph = graph();
    let scope = unique_name("terminal");
    let big = "t".repeat(45_000);
    let assembled = finish_with(
        prepare_basic(&graph, "target", &[], None, None, None),
        None,
        Some(&big),
        &scope,
        "terminal.md",
        MAX_INLINE_CONTEXT_CHARS,
    );
    assert!(assembled.summary.spilled.is_some());
    assert!(!assembled.summary.source_truncated);
    assert_eq!(
        assembled.summary.omitted_inline,
        vec!["terminal digest".to_owned()]
    );
    assert!(assembled.context.contains("Selected function:"));
    assert!(!assembled.context.contains(&big));
    cleanup_spill(&scope);
}

#[test]
fn malformed_quotes_are_rejected_before_any_output() {
    let graph = graph();
    let empty_path = [quote("", 1, 1, "x")];
    let error = prepare(PrepareInput {
        graph: &graph,
        store: None,
        root: None,
        scope_label: "Demo",
        fn_id: "target",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: None,
        focus: None,
        quoted_ranges: &empty_path,
    })
    .err()
    .expect("empty quote path must fail");
    assert!(error.contains("quoted range path is required"));

    let overflow = [quote("src/notes.ts", usize::MAX, usize::MAX, "one\ntwo")];
    let error = prepare(PrepareInput {
        graph: &graph,
        store: None,
        root: None,
        scope_label: "Demo",
        fn_id: "target",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: None,
        focus: None,
        quoted_ranges: &overflow,
    })
    .err()
    .expect("overflowing quote range must fail");
    assert!(error.contains("line numbers are too large"));

    let missing_text =
        serde_json::from_str::<QuotedFileRange>(r#"{"path":"src/a.ts","startLine":1,"endLine":1}"#);
    assert!(
        missing_text.is_err(),
        "quoted text is required by the contract"
    );
}

#[test]
fn unknown_selected_function_is_rejected_before_any_output() {
    let graph = graph();
    let error = prepare(PrepareInput {
        graph: &graph,
        store: None,
        root: None,
        scope_label: "Demo",
        fn_id: "missing",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: None,
        focus: None,
        quoted_ranges: &[],
    })
    .err()
    .expect("unknown function must fail");
    assert!(error.contains("unknown function in this scope: missing"));
}

#[test]
fn workbench_context_is_rendered_as_its_own_section() {
    let graph = graph();
    let prepared = prepare(PrepareInput {
        graph: &graph,
        store: None,
        root: None,
        scope_label: "Demo",
        fn_id: "target",
        include: &[],
        context_refs: &[],
        screen_snapshot: None,
        active_context: None,
        workbench_context: Some("API workbench live context: activeTab=scenarios variables={}"),
        focus: None,
        quoted_ranges: &[],
    })
    .expect("workbench context prepares");
    let assembled = finish_plain(prepared);
    assert!(assembled.context.contains("API workbench live context"));
    assert!(assembled.context.contains("activeTab=scenarios"));
}
