use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::effects::*;
use super::semantics::*;

/// PHP keywords and built-ins that are never meaningful step inputs.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "if",
    "else",
    "elseif",
    "endif",
    "switch",
    "case",
    "default",
    "endswitch",
    "try",
    "catch",
    "finally",
    "throw",
    "return",
    "echo",
    "print",
    "new",
    "function",
    "class",
    "public",
    "private",
    "protected",
    "static",
    "const",
    "true",
    "false",
    "null",
    "and",
    "or",
    "xor",
    "instanceof",
    "as",
    "foreach",
    "for",
    "while",
    "do",
    "break",
    "continue",
    "isset",
    "empty",
    "array",
    "self",
    "parent",
    "namespace",
    "use",
    "fn",
];

/// Call node kinds in this grammar; argument nodes are never callees.
pub(super) const CALL_KINDS: &[&str] = &[
    "function_call_expression",
    "member_call_expression",
    "nullsafe_member_call_expression",
    "scoped_call_expression",
];

/// Analyze one discovered function into ordered, deterministic facts.
///
/// The declaration node is located by exact source-slice match with a line+name
/// fallback; a miss returns the neutral `BodyAnalysis::default()` so a partially
/// discovered file cannot corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_php::LANGUAGE_PHP.into();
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
    let (purity, permissions, timeout_ms, runtime) = classify_php_effects(&slice);

    let body = function.child_by_field_name("body");
    let error_sites = collect_throw_sites(body.unwrap_or(function), source);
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
        Some(node) if node.kind() == "compound_statement" => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .map(unwrap_statement)
                .filter(|child| {
                    !matches!(
                        child.kind(),
                        "comment" | "text" | "php_tag" | "empty_statement"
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

/// Find the tightest declaration matching the recorded slice or line+name.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_function_nodes(root, source, found, &mut best);
    best
}

/// Depth-first walk that keeps the smallest matching declaration node.
pub(super) fn visit_function_nodes<'tree>(
    node: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
    best: &mut Option<Node<'tree>>,
) {
    if matches!(node.kind(), "function_definition" | "method_declaration") {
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

/// Descend through a hidden `statement` / `expression` supertype wrapper.
pub(super) fn unwrap_statement<'tree>(mut node: Node<'tree>) -> Node<'tree> {
    while matches!(node.kind(), "statement" | "expression") {
        let mut cursor = node.walk();
        // Bind the consumer so the iterator borrowing `cursor` is dropped first.
        let first = node.named_children(&mut cursor).next();
        match first {
            Some(child) => node = child,
            None => break,
        }
    }
    node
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

/// Look through an `expression_statement` wrapper to the expression it holds.
pub(super) fn statement_expression<'tree>(mut node: Node<'tree>) -> Node<'tree> {
    while matches!(node.kind(), "expression_statement" | "statement") {
        let mut cursor = node.walk();
        // Bind the consumer so the iterator borrowing `cursor` is dropped first.
        let first = node.named_children(&mut cursor).next();
        match first {
            Some(child) => node = child,
            None => break,
        }
    }
    node
}

/// Whether a node is one of the grammar's explicit call expressions.
pub(super) fn is_call(node: Node<'_>) -> bool {
    CALL_KINDS.contains(&node.kind())
}

/// Classify a statement according to the locked §4 step-3 mapping.
pub(super) fn classify_statement(statement: Node<'_>) -> StepKind {
    let core = statement_expression(statement);
    match core.kind() {
        // `echo` writes to the console; it is a Call step, not a Return.
        "echo_statement" | "print_intrinsic" => StepKind::Call,
        "return_statement" => StepKind::Return,
        "if_statement" | "else_if_clause" | "switch_statement" | "try_statement"
        | "for_statement" | "foreach_statement" | "while_statement" | "do_statement" => {
            StepKind::Branch
        }
        // An assignment whose right-hand side calls a function is a Call step.
        "assignment_expression" | "augmented_assignment_expression" => {
            if right_has_call(core) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
        "throw_expression" => StepKind::Transform,
        _ => {
            if is_call(core) || has_call(core) {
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
    error_sites: &[ThrowSite],
) -> (Step, Vec<String>) {
    let mut facts = statement_facts(statement, source, found, error_sites);
    let calls = collect_calls(statement, source);
    let callee_names: Vec<String> = calls.iter().map(|(_, name)| name.clone()).collect();
    let calls_fn_id = if facts.kind == StepKind::Call || facts.callee.as_deref() == Some("echo") {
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
        StepKind::Branch => match facts.guard_error.as_deref() {
            Some(code) => format!("throws {code} | continues"),
            None => format!("{} | continues", facts.condition),
        },
        _ => facts
            .declared_type
            .clone()
            .unwrap_or_else(|| "void".to_owned()),
    };

    let (comment_title, comment_detail) =
        preceding_slash_comments(source, statement.start_position().row);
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
    error_sites: &[ThrowSite],
) -> StatementFacts {
    let code = normalize_line(&node_text(&statement, source));
    let kind = classify_statement(statement);
    let core = statement_expression(statement);
    let assigned_name = assignment_left(core, source);
    let declared_type = declared_type(core, source, found, assigned_name.as_deref());
    let condition = condition_text(core, source);
    let calls = collect_calls(statement, source);
    let callee = if matches!(core.kind(), "echo_statement" | "print_intrinsic") {
        Some("echo".to_owned())
    } else {
        calls.first().map(|(_, name)| name.clone())
    };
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
pub(super) fn assignment_left(node: Node<'_>, source: &str) -> Option<String> {
    if !matches!(
        node.kind(),
        "assignment_expression" | "augmented_assignment_expression"
    ) {
        return None;
    }
    node.child_by_field_name("left")
        .map(|node| normalize_line(&node_text(&node, source)))
        .filter(|text| !text.is_empty())
}

/// Annotation when present, otherwise a conservative inference from the value.
pub(super) fn declared_type(
    node: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    assigned_name: Option<&str>,
) -> Option<String> {
    let name = assigned_name?;
    if let Some(annotation) = node
        .child_by_field_name("type")
        .map(|node| normalize_line(&node_text(&node, source)))
        .filter(|text| !text.is_empty())
    {
        return Some(format!("{name}: {}", annotation.trim_start_matches(':')));
    }
    let value = node.child_by_field_name("right")?;
    Some(format!("{name}: {}", infer_type(value, source, found)))
}

/// Infer a display type from a PHP literal, operator expression or parameter copy.
pub(super) fn infer_type(value: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    match value.kind() {
        "string" | "encapsed_string" | "heredoc" | "nowdoc" => "string".to_owned(),
        "integer" => "int".to_owned(),
        "float" => "float".to_owned(),
        "boolean" => "bool".to_owned(),
        "null" => "null".to_owned(),
        "array_creation_expression" => "array".to_owned(),
        "object_creation_expression" => first_expression_text(value, source),
        "binary_expression" => infer_binary_type(value, source, found),
        "unary_op_expression" | "update_expression" => infer_unary_type(value, source, found),
        "parenthesized_expression" | "error_suppression_expression" => {
            infer_wrapped_type(value, source, found)
        }
        "cast_expression" => infer_cast_type(value, source),
        "variable_name" => {
            let text = node_text(&value, source);
            let bare = text.trim().trim_start_matches('$');
            parameter_type(bare, &found.parameters).unwrap_or_else(|| "unknown".to_owned())
        }
        // A call's result cannot be inferred without cross-function data.
        _ => "unknown".to_owned(),
    }
}
