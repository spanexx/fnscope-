use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::super::discover::value_after_equals;

use super::effects::*;
use super::semantics::*;

/// C# keywords and built-in type names that are never referenced inputs.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "return",
    "if",
    "else",
    "switch",
    "case",
    "default",
    "try",
    "catch",
    "finally",
    "throw",
    "new",
    "var",
    "int",
    "string",
    "bool",
    "double",
    "float",
    "long",
    "short",
    "byte",
    "char",
    "object",
    "void",
    "decimal",
    "uint",
    "ulong",
    "true",
    "false",
    "null",
    "this",
    "base",
    "class",
    "struct",
    "record",
    "interface",
    "enum",
    "namespace",
    "using",
    "public",
    "private",
    "protected",
    "internal",
    "static",
    "readonly",
    "const",
    "async",
    "await",
    "in",
    "out",
    "ref",
    "is",
    "as",
    "foreach",
    "for",
    "while",
    "do",
    "break",
    "continue",
    "lock",
    "checked",
    "unchecked",
    "typeof",
    "sizeof",
    "nameof",
    "get",
    "set",
    "yield",
    "params",
    "sealed",
];

/// Nodes whose bodies belong to another callable and are not descended into.
pub(super) const OPAQUE_KINDS: &[&str] = &[
    "local_function_statement",
    "class_declaration",
    "struct_declaration",
    "record_declaration",
    "interface_declaration",
    "enum_declaration",
];

/// Analyze one discovered callable into ordered, deterministic facts.
///
/// The node is located by exact source slice with a line+name fallback. A miss
/// returns the neutral `BodyAnalysis::default()` so a partial file cannot
/// corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return BodyAnalysis::default();
    }
    let tree = match parser.parse(source, None) {
        Some(tree) => tree,
        None => return BodyAnalysis::default(),
    };
    let function = match find_function_node(tree.root_node(), source, found) {
        Some(node) => node,
        None => return BodyAnalysis::default(),
    };
    let slice = node_text(&function, source);
    let (purity, permissions, timeout_ms, runtime) = classify_effects(&slice);

    let body = function_body(function);
    let error_sites = match body {
        Some(node) => collect_throw_sites(node, source),
        None => Vec::new(),
    };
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

    let implicit_return = body.is_some_and(|node| node.kind() == "arrow_expression_clause");
    let statements: Vec<Node<'_>> = match body {
        Some(node) if node.kind() == "block" => block_statements(node),
        Some(node) if node.kind() == "arrow_expression_clause" => {
            node.named_child(0).into_iter().collect()
        }
        _ => Vec::new(),
    };

    for (index, statement) in statements.iter().enumerate() {
        let (step, calls) = build_step(
            *statement,
            source,
            found,
            known_names,
            index + 1,
            &error_sites,
            implicit_return,
        );
        analysis.steps.push(step);
        analysis.callee_names.extend(calls);
    }
    analysis
}

// ---------------------------------------------------------------------------
// Function location
// ---------------------------------------------------------------------------

/// Find the tightest callable node matching the recorded slice or line+name.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_nodes(root, source, found, &mut best);
    best
}

/// Depth-first walk that keeps the smallest matching callable node.
pub(super) fn visit_nodes<'tree>(
    node: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
    best: &mut Option<Node<'tree>>,
) {
    if node_matches(node, source, found) {
        let better = best.map_or(true, |current| {
            node_range_len(node) < node_range_len(current)
        });
        if better {
            *best = Some(node);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_nodes(child, source, found, best);
    }
}

/// Whether a node is the callable described by `found`.
pub(super) fn node_matches(node: Node<'_>, source: &str, found: &DiscoveredFn) -> bool {
    if !matches!(
        node.kind(),
        "method_declaration"
            | "constructor_declaration"
            | "local_function_statement"
            | "class_declaration"
            | "struct_declaration"
            | "record_declaration"
    ) {
        return false;
    }
    let text = node_text(&node, source);
    if text == found.source_code || text.trim() == found.source_code.trim() {
        return true;
    }
    if node.start_position().row + 1 != found.line {
        return false;
    }
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, source))
        .unwrap_or_default();
    if name != found.name {
        return false;
    }
    if matches!(
        node.kind(),
        "class_declaration" | "struct_declaration" | "record_declaration"
    ) {
        // A primary constructor's slice is a header prefix, so only a type
        // header that actually declares a parameter list can match it.
        return primary_parameter_list(node).is_some();
    }
    true
}

/// Byte span of a node, used only as a deterministic tie-breaker.
pub(super) fn node_range_len(node: Node<'_>) -> usize {
    node.end_byte().saturating_sub(node.start_byte())
}

/// The `parameter_list` child used by a C# 12 primary constructor.
pub(super) fn primary_parameter_list(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "parameter_list");
    found
}

/// The executable body of a callable; primary constructors have none.
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    if matches!(
        node.kind(),
        "class_declaration" | "struct_declaration" | "record_declaration"
    ) {
        return None;
    }
    node.child_by_field_name("body")
        .filter(|node| matches!(node.kind(), "block" | "arrow_expression_clause"))
}

/// Direct statements of a `block`, excluding comments and nested local functions.
pub(super) fn block_statements(body: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter(|child| child.kind() != "comment" && child.kind() != "local_function_statement")
        .collect()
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

/// Classify a statement by its C# node kind and initializer shape.
pub(super) fn classify_statement(statement: Node<'_>) -> StepKind {
    match statement.kind() {
        "if_statement" | "switch_statement" | "try_statement" => StepKind::Branch,
        "return_statement" => StepKind::Return,
        "local_declaration_statement" => {
            if initializer_has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
        "expression_statement" => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
        // A top-level throw is a transform; its failure lives in `errors`.
        "throw_statement" => StepKind::Transform,
        _ => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
    }
}

/// Build one ordered step plus the raw callee names encountered in it.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_step(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    known_names: &[String],
    index: usize,
    error_sites: &[ThrowSite],
    implicit_return: bool,
) -> (Step, Vec<String>) {
    let mut facts = statement_facts(statement, source, found, error_sites);
    if implicit_return {
        facts.kind = StepKind::Return;
    }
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

/// Collect the deterministic fields of one statement.
pub(super) fn statement_facts(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    error_sites: &[ThrowSite],
) -> StatementFacts {
    let kind = classify_statement(statement);
    let assigned_name = assignment_left(statement, source);
    let calls = collect_calls(statement, source);
    let guard_error = error_sites
        .iter()
        .find(|site| site.byte >= statement.start_byte() && site.byte < statement.end_byte())
        .map(|site| site.code.clone());
    StatementFacts {
        kind,
        code: normalize_line(&node_text(&statement, source)),
        inputs: collect_inputs(statement, source),
        declared_type: declared_type(statement, source, found, assigned_name.as_deref()),
        condition: condition_text(statement, source),
        callee: calls.first().map(|(_, name)| name.clone()),
        assigned_name,
        guard_error,
    }
}

/// Left-hand target of an assignment or a local variable declaration.
pub(super) fn assignment_left(statement: Node<'_>, source: &str) -> Option<String> {
    match statement.kind() {
        "local_declaration_statement" => {
            let mut cursor = statement.walk();
            let declarator = statement
                .named_children(&mut cursor)
                .find(|child| child.kind() == "variable_declaration")?
                .named_child(0)?;
            declarator
                .child_by_field_name("name")
                .map(|node| node_text(&node, source).trim().to_owned())
        }
        "expression_statement" => {
            let mut cursor = statement.walk();
            let assignment = statement
                .named_children(&mut cursor)
                .find(|child| child.kind() == "assignment_expression")?;
            assignment
                .child_by_field_name("left")
                .map(|node| normalize_line(&node_text(&node, source)))
        }
        _ => None,
    }
}
