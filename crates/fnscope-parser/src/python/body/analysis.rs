use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::semantics::*;

/// Python keywords that must never be reported as referenced identifiers.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "return", "if", "elif", "else", "raise", "def", "class", "for", "while", "in", "not", "and",
    "or", "None", "True", "False", "async", "await", "with", "as", "try", "except", "finally",
    "lambda", "pass", "break", "continue", "import", "from", "yield", "global", "nonlocal",
    "assert", "del",
];

/// Analyze one discovered function into ordered, deterministic facts.
///
/// The function node is located by exact source slice with a line/name fallback.
/// When no node matches, the neutral `BodyAnalysis::default()` is returned so a
/// partially discovered file cannot corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let language: tree_sitter::Language = tree_sitter_python::LANGUAGE.into();
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return BodyAnalysis::default();
    }
    let tree = match parser.parse(source, None) {
        Some(tree) => tree,
        None => return BodyAnalysis::default(),
    };
    let root = tree.root_node();
    let function = match find_function_node(root, source, found) {
        Some(node) => node,
        None => return BodyAnalysis::default(),
    };
    let slice = node_text(&function, source);
    let (purity, permissions, timeout_ms, runtime) = classify_python_effects(&slice);

    let body = function_body(function);
    let error_sites = collect_raise_sites(body.unwrap_or(function), source);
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
        Some(node) if node.kind() == "block" => {
            let mut cursor = node.walk();
            let body_statements: Vec<Node<'_>> = node
                .named_children(&mut cursor)
                .filter(|child| {
                    let kind = child.kind();
                    if kind == "comment" {
                        return false;
                    }
                    if kind == "expression_statement" && is_docstring(*child, source) {
                        return false;
                    }
                    true
                })
                .collect();
            body_statements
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

/// Finds the tightest `function_definition` matching the recorded slice or line+name.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_function_nodes(root, source, found, &mut best);
    best
}

/// Depth-first walk that keeps the smallest matching function node.
pub(super) fn visit_function_nodes<'tree>(
    node: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
    best: &mut Option<Node<'tree>>,
) {
    if node.kind() == "function_definition" {
        let text = node_text(&node, source);
        let exact = text == found.source_code || text.trim() == found.source_code.trim();
        let same_line = node.start_position().row + 1 == found.line;
        let same_name = node
            .child_by_field_name("name")
            .map(|name| {
                let name = node_text(&name, source);
                name == found.name || name == found.qualified_name
            })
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

/// The `body` field, which is a `block` for normal functions or one statement.
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("body")
}

/// Whether an `expression_statement` holds only a docstring literal.
pub(super) fn is_docstring(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "expression_statement" {
        return false;
    }
    let mut cursor = node.walk();
    let has_string = node
        .named_children(&mut cursor)
        .any(|child| matches!(child.kind(), "string" | "concatenated_string"));
    has_string
        && (node_text(&node, source).trim_start().starts_with('"')
            || node_text(&node, source).trim_start().starts_with('\''))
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

/// Classify a statement by its Python node kind, exactly as the contract maps it.
pub(super) fn classify_statement(statement: Node<'_>) -> StepKind {
    match statement.kind() {
        "return_statement" => StepKind::Return,
        "if_statement" | "match_statement" => StepKind::Branch,
        "assignment" | "augmented_assignment" | "named_expression" | "raise_statement" => {
            StepKind::Transform
        }
        _ => {
            let core = statement_expression(statement);
            if core.kind() == "call" || has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
    }
}

/// Build one ordered step plus the raw callee names encountered in it.
pub(super) fn build_step(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    known_names: &[String],
    index: usize,
    error_sites: &[RaiseSite],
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
        _ => facts
            .declared_type
            .clone()
            .unwrap_or_else(|| "void".to_owned()),
    };

    let (comment_title, comment_detail) =
        preceding_hash_comments(source, statement.start_position().row);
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

/// Collect the deterministic fields of one statement.
pub(super) fn statement_facts(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    error_sites: &[RaiseSite],
) -> StatementFacts {
    let code = normalize_line(&node_text(&statement, source));
    let kind = classify_statement(statement);
    let assigned_name = assignment_left(statement, source);
    let declared_type = declared_type(statement, source, found, assigned_name.as_deref());
    let condition = condition_text(statement, source);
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

/// Left-hand target of an assignment or augmented assignment.
pub(super) fn assignment_left(statement: Node<'_>, source: &str) -> Option<String> {
    if !matches!(statement.kind(), "assignment" | "augmented_assignment") {
        return None;
    }
    statement
        .child_by_field_name("left")
        .map(|node| normalize_line(&node_text(&node, source)))
        .filter(|text| !text.is_empty())
}

/// Annotation when present, otherwise a conservative inference from the value.
pub(super) fn declared_type(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    assigned_name: Option<&str>,
) -> Option<String> {
    let name = assigned_name?;
    if let Some(node) = statement.child_by_field_name("type") {
        let annotation = normalize_line(&node_text(&node, source))
            .trim_start_matches(':')
            .trim()
            .to_owned();
        if !annotation.is_empty() {
            return Some(format!("{name}: {annotation}"));
        }
    }
    let value = statement.child_by_field_name("right")?;
    Some(format!("{name}: {}", infer_type(value, source, found)))
}

/// Infer a display type from a Python literal or a parameter's annotation.
pub(super) fn infer_type(value: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    match value.kind() {
        "string" | "concatenated_string" => "string".to_owned(),
        "integer" => "int".to_owned(),
        "float" => "float".to_owned(),
        "true" | "false" => "bool".to_owned(),
        "none" => "None".to_owned(),
        "list" => "list".to_owned(),
        "dictionary" => "dict".to_owned(),
        "tuple" => "tuple".to_owned(),
        "identifier" => parameter_type(&node_text(&value, source), &found.parameters)
            .unwrap_or_else(|| "unknown".to_owned()),
        _ => "unknown".to_owned(),
    }
}

/// Look up a declared parameter type for simple identifier-to-identifier copies.
pub(super) fn parameter_type(name: &str, parameters: &[Parameter]) -> Option<String> {
    parameters
        .iter()
        .find(|parameter| parameter.name == name && !parameter.type_.trim().is_empty())
        .map(|parameter| parameter.type_.clone())
}

/// Condition of an `if` or subject of a `match`, normalized for display.
pub(super) fn condition_text(statement: Node<'_>, source: &str) -> String {
    statement
        .child_by_field_name("condition")
        .or_else(|| statement.child_by_field_name("subject"))
        .map(|node| normalize_line(&node_text(&node, source)))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "condition".to_owned())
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

/// Whether any call expression occurs below a node, excluding nested functions.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if node.kind() == "call" {
        return true;
    }
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).any(|child| {
        !matches!(
            child.kind(),
            "function_definition" | "lambda" | "class_definition"
        ) && has_call(child)
    });
    found
}

/// All call expressions below a node as `(start byte, bare callee name)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}
