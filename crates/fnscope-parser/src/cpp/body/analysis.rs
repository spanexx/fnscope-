use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::Node;

use super::super::discover::{
    declarator_identity, find_function_declarator, node_text, normalize_line, parse_tree, unquote,
};
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::effects::*;
use super::semantics::*;

/// Grammar keywords that must never be reported as referenced identifiers.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "false",
    "float",
    "for",
    "goto",
    "if",
    "int",
    "long",
    "namespace",
    "new",
    "nullptr",
    "NULL",
    "operator",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "typename",
    "using",
    "void",
    "volatile",
    "while",
];

/// Analyse one discovered C++ function and return deterministic execution facts.
///
/// A function node is located by exact source slice, with a line/name fallback.
/// When no node matches, the neutral [`BodyAnalysis::default`] is returned so a
/// partially parsed file cannot corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return BodyAnalysis::default(),
    };
    let root = tree.root_node();
    let fn_node = match find_function_node(root, source, found) {
        Some(node) => node,
        None => return BodyAnalysis::default(),
    };
    let slice = node_text(fn_node, source.as_bytes());

    // Effects are read from the whole function text, not just its body, so a
    // guard or default expression in the header is also considered.
    let (purity, permissions, timeout_ms, runtime) = classify_cpp_effects(&slice);

    let body = function_body(fn_node);
    let scope = body.unwrap_or(fn_node);
    let error_sites = collect_error_sites(scope, source);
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

    let statements = match body {
        Some(node) => top_statements(node),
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
// Function location and statement order
// ---------------------------------------------------------------------------

/// Whether a node kind can be the discovered C++ function itself.
pub(super) fn is_function_kind(node: Node<'_>) -> bool {
    if node.kind() == "function_definition" {
        return true;
    }
    matches!(node.kind(), "field_declaration" | "declaration")
        && find_function_declarator(node).is_some()
}

/// Find the smallest C++ function node matching the discovery record.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_function_nodes(root, source, found, &mut best);
    best
}

/// Recursive half of [`find_function_node`], keeping the tightest matching node.
pub(super) fn visit_function_nodes<'tree>(
    node: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
    best: &mut Option<Node<'tree>>,
) {
    if is_function_kind(node) {
        let text = node_text(node, source.as_bytes());
        let exact = text == found.source_code || text.trim() == found.source_code.trim();
        let same_line = node.start_position().row + 1 == found.line;
        let same_name = find_function_declarator(node)
            .map(|declarator| declarator_identity(declarator, source.as_bytes()).0 == found.name)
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

/// Return the body block of a function definition, if it has one.
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    if let Some(body) = node.child_by_field_name("body") {
        if body.kind() == "compound_statement" {
            return Some(body);
        }
    }
    let mut cursor = node.walk();
    // Bind the consumer: a tail-expression iterator would outlive `cursor`.
    let block = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "compound_statement");
    block
}

/// Top-level statements of a compound body in source order, comments excluded.
///
/// Tree-sitter-cpp 0.23.4 has no `statement_list` wrapper, but the defensive
/// lookup keeps this pass correct if a future grammar reintroduces one.
pub(super) fn top_statements<'tree>(body: Node<'tree>) -> Vec<Node<'tree>> {
    let container = {
        let mut cursor = body.walk();
        // Bind the consumer so the iterator temporary drops before `cursor`.
        let list = body
            .named_children(&mut cursor)
            .find(|child| child.kind() == "statement_list");
        list.unwrap_or(body)
    };
    let mut cursor = container.walk();
    let items: Vec<Node<'tree>> = container
        .named_children(&mut cursor)
        .filter(|child| child.kind() != "comment")
        .collect();
    items
}

// ---------------------------------------------------------------------------
// Step construction
// ---------------------------------------------------------------------------

/// Everything needed to describe one C++ statement, gathered in one AST walk.
pub(super) struct StatementFacts {
    pub(super) kind: StepKind,
    pub(super) condition: String,
    pub(super) callee: Option<String>,
    pub(super) guard_error: Option<String>,
}

/// One assignment target and its declared or inferred display type.
pub(super) struct Declaration {
    pub(super) name: String,
    pub(super) type_: Option<String>,
}

/// Build one ordered step plus the raw callee names it contains.
pub(super) fn build_step(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    known_names: &[String],
    index: usize,
    error_sites: &[ErrorSite],
) -> (Step, Vec<String>) {
    let code = normalize_line(&node_text(statement, source.as_bytes()));
    let calls = collect_calls(statement, source);
    let callee_names: Vec<String> = calls.iter().map(|(_, name)| name.clone()).collect();
    let kind = step_kind(statement, source);
    let declaration = first_declaration(statement, source, found);
    let condition = branch_condition(statement, source);
    let guard_error = error_sites
        .iter()
        .find(|site| site.byte >= statement.start_byte() && site.byte < statement.end_byte())
        .map(|site| site.code.clone());
    let callee = calls.first().map(|(_, name)| name.clone());
    let calls_fn_id = if kind == StepKind::Call {
        calls
            .iter()
            .find(|(_, name)| known_names.iter().any(|known| known == name))
            .map(|(_, name)| name.clone())
    } else {
        None
    };

    let output = match kind {
        StepKind::Return => {
            if found.returns.type_.trim().is_empty() {
                "void".to_owned()
            } else {
                found.returns.type_.clone()
            }
        }
        StepKind::Branch => match guard_error.as_deref() {
            Some(code) => format!("throws {code} | continues"),
            None => format!("{condition} | continues"),
        },
        StepKind::Call => declaration
            .as_ref()
            .and_then(|item| item.type_.clone())
            .unwrap_or_else(|| "void".to_owned()),
        StepKind::Transform => declaration
            .as_ref()
            .and_then(|item| item.type_.clone())
            .or_else(|| declaration.as_ref().map(|item| item.name.clone()))
            .unwrap_or_else(|| "value".to_owned()),
    };

    let facts = StatementFacts {
        kind,
        condition,
        callee,
        guard_error,
    };
    let (comment_title, comment_detail) =
        preceding_comments(source, statement.start_position().row);
    let title =
        comment_title.unwrap_or_else(|| fallback_title(&facts, declaration.as_ref(), &output));
    let detail =
        comment_detail.unwrap_or_else(|| fallback_detail(&facts, declaration.as_ref(), &output));

    let step = Step {
        input_ids: Vec::new(),
        id: format!("step-{index}"),
        kind: facts.kind,
        calls_fn_id,
        title,
        code,
        inputs: collect_inputs(statement, source),
        output,
        detail,
        ..Default::default()
    };
    (step, callee_names)
}

/// Classify a statement into the four contract step kinds.
pub(super) fn step_kind(statement: Node<'_>, source: &str) -> StepKind {
    match statement.kind() {
        "return_statement" => StepKind::Return,
        "if_statement" | "switch_statement" | "try_statement" => StepKind::Branch,
        _ => {
            if collect_calls(statement, source).is_empty() {
                StepKind::Transform
            } else {
                StepKind::Call
            }
        }
    }
}

/// Default title when no annotated comment precedes the statement.
pub(super) fn fallback_title(
    facts: &StatementFacts,
    declaration: Option<&Declaration>,
    output: &str,
) -> String {
    match facts.kind {
        StepKind::Call => format!("Call {}()", facts.callee.as_deref().unwrap_or("unknown")),
        StepKind::Branch => {
            let label = match facts.guard_error.as_deref() {
                Some(code) => format!("throws {code}"),
                None => facts.condition.clone(),
            };
            format!("Guard: {}", truncate(&label, 48))
        }
        StepKind::Return => format!("Return {output}"),
        StepKind::Transform => format!(
            "Transform {}",
            declaration
                .map(|item| item.name.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("value")
        ),
    }
}

/// Default detail when no second comment line precedes the statement.
pub(super) fn fallback_detail(
    facts: &StatementFacts,
    declaration: Option<&Declaration>,
    output: &str,
) -> String {
    match facts.kind {
        StepKind::Call => format!("Calls {}().", facts.callee.as_deref().unwrap_or("unknown")),
        StepKind::Branch => {
            let label = match facts.guard_error.as_deref() {
                Some(code) => format!("throws {code}"),
                None => facts.condition.clone(),
            };
            format!("Checks {label} and may exit early.")
        }
        StepKind::Return => format!("Returns {output} to the caller."),
        StepKind::Transform => format!(
            "Assigns {} from the expression.",
            declaration
                .map(|item| item.name.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("value")
        ),
    }
}

/// Shorten a condition for human-readable labels without cutting mid-code badly.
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

/// All call expressions below a node, as `(start byte, bare callee name)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}

/// Recursive half of [`collect_calls`], including stream writes and constructors.
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if node.kind() == "call_expression" {
        if let Some(name) = callee_name(node, source) {
            out.push((node.start_byte(), name));
        }
    } else if node.kind() == "binary_expression" {
        if let Some(name) = stream_callee(node, source) {
            out.push((node.start_byte(), name));
        }
    } else if node.kind() == "init_declarator" {
        if let Some(value) = node.child_by_field_name("value") {
            if value.kind() == "argument_list" {
                let name = node
                    .parent()
                    .and_then(|parent| parent.child_by_field_name("type"))
                    .map(|type_node| {
                        last_identifier(type_node, source).unwrap_or_else(|| {
                            normalize_line(&node_text(type_node, source.as_bytes()))
                        })
                    })
                    .unwrap_or_default();
                if !name.is_empty() {
                    out.push((node.start_byte(), name));
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_calls(child, source, out);
    }
}

/// Bare name of a call target: the last identifier of `a.b.c(...)` is `c`.
pub(super) fn callee_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = call
        .child_by_field_name("function")
        .or_else(|| call.named_child(0))?;
    last_identifier(target, source)
}
