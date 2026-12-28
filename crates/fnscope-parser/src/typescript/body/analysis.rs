use std::collections::BTreeSet;

use fnscope_model::{step_code_hash, ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Language, Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::effects::*;
use super::semantics::*;

/// Grammar keywords that must never be reported as referenced identifiers.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "const", "let", "var", "return", "await", "new", "if", "else", "throw", "fn", "mut", "pub",
    "impl", "self", "Self", "match", "use", "as", "in", "ref", "move", "async", "static", "struct",
    "enum", "trait", "where", "break", "continue", "crate", "super", "Err", "Ok",
];

/// Arithmetic operators whose operands are treated as producing a number.
pub(super) const NUMBER_OPERATORS: &[&str] = &["*", "/", "%", "-", "+", "**"];

/// Analyses one function body and returns deterministic execution facts.
///
/// The function node is located by its exact source slice, with a line/name
/// fallback. When no node matches, the neutral `BodyAnalysis::default()` is
/// returned so a partially discovered file cannot corrupt a manifest.
pub fn analyze(
    found: &DiscoveredFn,
    language: Language,
    source: &str,
    known_names: &[String],
) -> BodyAnalysis {
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return BodyAnalysis::default();
    }
    let tree = match parser.parse(source, None) {
        Some(tree) => tree,
        None => return BodyAnalysis::default(),
    };
    let root = tree.root_node();

    let fn_node = match find_function_node(root, source, found) {
        Some(node) => node,
        None => return BodyAnalysis::default(),
    };
    let slice = node_text(fn_node, source);

    // Effects are classified from the whole function text, not just the body,
    // so parameter defaults and inline type guards are also considered.
    let (purity, permissions, timeout_ms, runtime) = classify_effects(&slice);

    let body = function_body(fn_node);
    let error_sites = collect_throw_sites(body.unwrap_or(fn_node), source);
    let errors = build_errors(&error_sites);

    let mut analysis = BodyAnalysis {
        steps: Vec::new(),
        errors,
        purity,
        permissions,
        callee_names: Vec::new(),
        timeout_ms,
        runtime,
    };

    let statements: Vec<Node<'_>> = match body {
        Some(node) if matches!(node.kind(), "statement_block" | "block") => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .filter(|child| {
                    !matches!(
                        child.kind(),
                        "comment"
                            | "line_comment"
                            | "block_comment"
                            | "empty_statement"
                            | "attribute_item"
                    )
                })
                .collect()
        }
        Some(node) => vec![node],
        None => Vec::new(),
    };

    for (index, statement) in statements.iter().enumerate() {
        let (step, calls) = build_step(
            *statement,
            source,
            found,
            known_names,
            index + 1,
            &error_sites,
        );
        analysis.steps.push(step);
        analysis.callee_names.extend(calls);
    }

    analysis
}

// ---------------------------------------------------------------------------
// Function location
// ---------------------------------------------------------------------------

/// Whether a node kind can be the discovered function itself.
pub(super) fn is_function_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "function"
            | "generator_function"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
            | "function_signature"
            | "function_item"
            | "function_signature_item"
    )
}

/// Finds the smallest function node matching the recorded slice, or the node on
/// the recorded line whose name agrees with the discovery record.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_function_nodes(root, source, found, &mut best);
    best
}

/// Depth-first walk that keeps the tightest matching function node.
pub(super) fn visit_function_nodes<'tree>(
    node: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
    best: &mut Option<Node<'tree>>,
) {
    if is_function_kind(node.kind()) {
        let text = node_text(node, source);
        let exact = text == found.source_code || text.trim() == found.source_code.trim();
        let same_line = node.start_position().row + 1 == found.line;
        let same_name = function_name(node, source)
            .map(|name| name == found.name || name == found.qualified_name)
            .unwrap_or(false);

        if exact || (same_line && same_name) {
            let better = best.map_or(true, |current| {
                node_range_len(node) < node_range_len(current)
            });
            if better {
                *best = Some(node);
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_function_nodes(child, source, found, best);
    }
}

/// Byte span of a node, used only as a deterministic tie-breaker.
pub(super) fn node_range_len(node: Node<'_>) -> usize {
    node.end_byte().saturating_sub(node.start_byte())
}

/// Reads a function name from its own `name` field or its binding parent.
pub(super) fn function_name(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(name) = node.child_by_field_name("name") {
        let text = node_text(name, source);
        if !text.is_empty() {
            return Some(text);
        }
    }
    let parent = node.parent()?;
    let field = match parent.kind() {
        "variable_declarator" => "name",
        "assignment_expression" => "left",
        "pair" => "key",
        _ => return None,
    };
    parent
        .child_by_field_name(field)
        .map(|name| node_text(name, source))
}

/// Returns the statement block (or the expression body of a compact arrow).
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body);
    }
    // A few grammars expose the block as a named child without a field name.
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "statement_block");
    found
}

// ---------------------------------------------------------------------------
// Step construction
// ---------------------------------------------------------------------------

/// Everything needed to describe one statement, gathered in one AST walk.
pub(super) struct StatementFacts {
    pub(super) kind: StepKind,
    pub(super) code: String,
    pub(super) inputs: Vec<String>,
    pub(super) assigned_name: Option<String>,
    pub(super) declared_type: Option<String>,
    pub(super) condition: String,
    pub(super) callee: Option<String>,
    pub(super) guard_error: Option<String>,
}

/// Look through `expression_statement` wrappers to the expression they contain.
pub(super) fn statement_expression(node: Node<'_>) -> Node<'_> {
    let mut current = node;
    while current.kind() == "expression_statement" {
        let mut cursor = current.walk();
        let first = current.named_children(&mut cursor).next();
        match first {
            Some(child) => current = child,
            None => break,
        }
    }
    current
}

/// Builds one ordered step plus the raw callee names encountered in it.
pub(super) fn build_step(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    known_names: &[String],
    index: usize,
    error_sites: &[ThrowSite],
) -> (Step, Vec<String>) {
    let facts = statement_facts(statement, source, found, error_sites);
    let calls = collect_calls(statement, source);
    let callee_names: Vec<String> = calls.iter().map(|(_, name)| name.clone()).collect();
    let calls_fn_id = if facts.kind == StepKind::Call {
        calls
            .iter()
            .find(|(_, name)| known_names.iter().any(|known| known == name))
            .map(|(_, name)| name.clone())
    } else {
        None
    };
    let output = match facts.kind {
        StepKind::Return => {
            if found.returns.type_.trim().is_empty() {
                "void".to_owned()
            } else {
                found.returns.type_.clone()
            }
        }
        StepKind::Branch => match facts.guard_error {
            Some(ref code) => format!("throws {} | continues", code),
            None => format!("{} | continues", facts.condition),
        },
        _ => facts
            .declared_type
            .clone()
            .unwrap_or_else(|| "void".to_owned()),
    };

    let (comment_title, comment_detail) =
        preceding_comments(source, statement.start_position().row);
    let title = comment_title.unwrap_or_else(|| fallback_title(&facts, &output));
    let detail = comment_detail.unwrap_or_else(|| fallback_detail(&facts, &output));

    let start_line = statement.start_position().row.saturating_add(1) as u32;
    let end_line = statement.end_position().row.saturating_add(1) as u32;
    let code = facts.code;
    let hash = step_code_hash(&code);
    let step = Step {
        input_ids: Vec::new(),
        id: format!("step-{}", index),
        kind: facts.kind,
        calls_fn_id,
        title,
        code,
        inputs: facts.inputs,
        output,
        detail,
        line: Some(start_line),
        end_line: Some(end_line),
        code_hash: Some(hash),
        ..Default::default()
    };
    (step, callee_names)
}

/// Collects the deterministic fields of a statement.
pub(super) fn statement_facts(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    error_sites: &[ThrowSite],
) -> StatementFacts {
    let code = normalize_line(&node_text(statement, source));
    let core = statement_expression(statement);
    let kind = match core.kind() {
        "return_statement" | "return_expression" => StepKind::Return,
        "if_statement" | "switch_statement" | "if_expression" | "match_expression" => {
            StepKind::Branch
        }
        _ => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
    };

    let declarator = first_declarator(statement);
    let assigned_name = declarator
        .and_then(|node| node.child_by_field_name("name"))
        .map(|name| normalize_line(&node_text(name, source)))
        .filter(|name| !name.is_empty());
    let declared_type = declarator.and_then(|node| declared_type(node, source, found));

    let condition_node = core
        .child_by_field_name("condition")
        .or_else(|| core.child_by_field_name("value"));
    let condition = condition_node
        .map(|node| normalize_line(&node_text(node, source)))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "condition".to_owned());

    let calls = collect_calls(statement, source);
    let callee = calls.first().map(|(_, name)| name.clone());

    let guard_error = error_sites
        .iter()
        .find(|site| site.byte >= statement.start_byte() && site.byte < statement.end_byte())
        .map(|site| site.code.clone());

    StatementFacts {
        kind,
        code,
        inputs: collect_inputs(statement, source),
        assigned_name,
        declared_type,
        condition,
        callee,
        guard_error,
    }
}

/// Default title when no annotated comment precedes the statement.
pub(super) fn fallback_title(facts: &StatementFacts, output: &str) -> String {
    match facts.kind {
        StepKind::Call => format!("Call {}()", facts.callee.as_deref().unwrap_or("unknown")),
        StepKind::Branch => format!("Guard: {}", truncate(&facts.condition, 48)),
        StepKind::Return => format!("Return {}", output),
        StepKind::Transform => format!(
            "Transform {}",
            facts.assigned_name.as_deref().unwrap_or("value")
        ),
    }
}

/// Default detail when no second comment line precedes the statement.
pub(super) fn fallback_detail(facts: &StatementFacts, output: &str) -> String {
    match facts.kind {
        StepKind::Call => format!("Calls {}().", facts.callee.as_deref().unwrap_or("unknown")),
        StepKind::Branch => format!(
            "Checks {} and may exit early.",
            truncate(&facts.condition, 48)
        ),
        StepKind::Return => format!("Returns {} to the caller.", output),
        StepKind::Transform => format!(
            "Assigns {} from the expression.",
            facts.assigned_name.as_deref().unwrap_or("value")
        ),
    }
}

/// Shortens a condition for human-readable labels without cutting mid-code badly.
pub(super) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Calls and inputs
// ---------------------------------------------------------------------------

/// Whether any call expression occurs below this node (excluding nested functions).
pub(super) fn has_call(node: Node<'_>) -> bool {
    if node.kind() == "call_expression" {
        return true;
    }
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).any(|child| {
        !matches!(
            child.kind(),
            "arrow_function"
                | "function_expression"
                | "method_definition"
                | "function_item"
                | "function_signature_item"
                | "closure_expression"
        ) && has_call(child)
    });
    found
}

/// All call expressions below a node, as `(start byte, bare callee name)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}
