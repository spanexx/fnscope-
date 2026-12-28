use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::kotlin::kotlin_language;
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::effects::*;
use super::semantics::*;

/// Grammar keywords that must never be reported as referenced identifiers.
/// Grammar-only wrapper and supertype nodes that hide the payload we filter on.
pub(super) const WRAPPER_KINDS: &[&str] = &[
    "statement",
    "declaration",
    "class_member_declaration",
    "expression",
    "primary_expression",
    "index_expression",
    "annotated_expression",
];

pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "break",
    "catch",
    "class",
    "companion",
    "constructor",
    "continue",
    "do",
    "else",
    "false",
    "finally",
    "for",
    "fun",
    "if",
    "in",
    "is",
    "it",
    "null",
    "object",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "val",
    "var",
    "when",
    "while",
];

/// Analyze one discovered Kotlin function and return deterministic execution facts.
///
/// A function node is located by exact source slice, with a line/name fallback.
/// When no node matches, the neutral [`BodyAnalysis::default`] is returned so a
/// partially parsed file cannot corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let mut parser = Parser::new();
    let language = kotlin_language();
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

    // Effects are read from the whole function text so a guard or default
    // expression in the header is also considered.
    let (purity, permissions, timeout_ms, runtime) = classify_kotlin_effects(&slice);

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

    let statements: Vec<Node<'_>> = match body {
        Some(node) => {
            let mut cursor = node.walk();
            let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
            // In the `-ng` grammar a `function_body` wraps a `block`, whose
            // children are `statement` nodes; an expression body holds its
            // expression directly and has no `block`.
            let container = if node.kind() == "function_body" {
                children
                    .iter()
                    .find(|child| child.kind() == "block")
                    .copied()
                    .unwrap_or(node)
            } else {
                node
            };
            let mut statement_cursor = container.walk();
            container
                .named_children(&mut statement_cursor)
                .filter(|child| {
                    !matches!(
                        child.kind(),
                        "line_comment" | "block_comment" | "label" | "annotation"
                    )
                })
                .map(unwrap)
                .filter(|child| child.kind() != "line_comment" && child.kind() != "block_comment")
                .collect()
        }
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

/// Whether a node kind can be the discovered Kotlin function itself.
pub(super) fn is_function_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration" | "secondary_constructor" | "primary_constructor"
    )
}

/// Find the smallest Kotlin function node matching the discovery record.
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
    if is_function_kind(node.kind()) {
        let text = node_text(node, source);
        let exact = text == found.source_code || text.trim() == found.source_code.trim();
        let same_line = node.start_position().row + 1 == found.line;
        let name_matches = match node.kind() {
            "function_declaration" => declared_name(node, source) == found.name,
            "primary_constructor" | "secondary_constructor" => found.name == "<init>",
            _ => false,
        };
        if exact || (same_line && name_matches) {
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

/// Return the body wrapper of a function or constructor.
///
/// Secondary constructors hold a `block` directly; declarations hold a
/// `function_body` that in turn holds a `block` or a bare expression.
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    if matches!(node.kind(), "secondary_constructor" | "primary_constructor") {
        return children_vec(node)
            .into_iter()
            .find(|child| child.kind() == "block");
    }
    children_vec(node)
        .into_iter()
        .find(|child| child.kind() == "function_body")
}

// ---------------------------------------------------------------------------
// Step construction
// ---------------------------------------------------------------------------

/// Everything needed to describe one Kotlin statement, gathered in one AST walk.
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
    let mut facts = statement_facts(statement, source, found, error_sites);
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
    if let Some(resolved) = calls_fn_id.as_deref() {
        facts.callee = Some(resolved.to_owned());
    }

    let output = match facts.kind {
        StepKind::Return => {
            if found.returns.type_.trim().is_empty() {
                "void".to_owned()
            } else {
                found.returns.type_.clone()
            }
        }
        StepKind::Branch => match facts.guard_error {
            Some(ref code) => format!("throws {code} | continues"),
            None => format!("{} | continues", facts.condition),
        },
        StepKind::Call => facts
            .declared_type
            .clone()
            .unwrap_or_else(|| "void".to_owned()),
        StepKind::Transform => facts
            .declared_type
            .clone()
            .or_else(|| facts.assigned_name.clone())
            .unwrap_or_else(|| "value".to_owned()),
    };

    let (comment_title, comment_detail) =
        preceding_comments(source, statement.start_position().row);
    let title = comment_title.unwrap_or_else(|| fallback_title(&facts, &output));
    let detail = comment_detail.unwrap_or_else(|| fallback_detail(&facts, &output));

    let step = Step {
        input_ids: Vec::new(),
        id: format!("step-{index}"),
        kind: facts.kind,
        calls_fn_id,
        title,
        code: facts.code,
        inputs: facts.inputs,
        output,
        detail,
        ..Default::default()
    };
    (step, callee_names)
}

/// Collect the deterministic fields of one Kotlin statement.
pub(super) fn statement_facts(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    error_sites: &[ErrorSite],
) -> StatementFacts {
    let code = normalize_line(&node_text(statement, source));
    let kind = step_kind(statement, source);
    let declaration = first_declaration(statement, source, found);
    let assigned_name = declaration.as_ref().map(|item| item.name.clone());
    let declared_type = declaration.as_ref().and_then(|item| item.type_.clone());
    let condition = branch_condition(statement, source);
    let callee = collect_calls(statement, source)
        .first()
        .map(|(_, name)| name.clone());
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

/// Classify a statement into the four contract step kinds.
pub(super) fn step_kind(statement: Node<'_>, source: &str) -> StepKind {
    match statement.kind() {
        "return_expression" => StepKind::Return,
        // A `throw_expression` exits with an error, captured in `errors` rather
        // than presented as a value-producing return step.
        "throw_expression" => StepKind::Transform,
        "if_expression" | "when_expression" | "try_expression" => StepKind::Branch,
        "property_declaration"
        | "variable_declaration"
        | "multi_variable_declaration"
        | "assignment" => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
        "call_expression" => {
            // `require`/`check` are guard clauses, not ordinary calls: the
            // spec treats a guard that may exit early as a branch.
            if guard_call(statement, source).is_some() {
                StepKind::Branch
            } else {
                StepKind::Call
            }
        }
        _ => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
    }
}

/// Default title when no annotated comment precedes the statement.
pub(super) fn fallback_title(facts: &StatementFacts, output: &str) -> String {
    match facts.kind {
        StepKind::Call => format!("Call {}()", facts.callee.as_deref().unwrap_or("unknown")),
        StepKind::Branch => format!("Guard: {}", truncate(&facts.condition, 48)),
        StepKind::Return => format!("Return {output}"),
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
        StepKind::Return => format!("Returns {output} to the caller."),
        StepKind::Transform => format!(
            "Assigns {} from the expression.",
            facts.assigned_name.as_deref().unwrap_or("value")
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

/// Whether any call expression occurs below this node, excluding nested functions.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if node.kind() == "call_expression" {
        return true;
    }
    children_vec(node).into_iter().any(|child| {
        !matches!(
            child.kind(),
            "function_declaration"
                | "lambda_literal"
                | "anonymous_function"
                | "class_declaration"
                | "object_declaration"
        ) && has_call(child)
    })
}
