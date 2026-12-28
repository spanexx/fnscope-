use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::effects::*;
use super::semantics::*;

/// Grammar keywords that must never be reported as referenced identifiers.
pub(super) const NON_INPUT_WORDS: &[&str] = &[
    "let",
    "var",
    "return",
    "throw",
    "throws",
    "if",
    "guard",
    "else",
    "switch",
    "case",
    "default",
    "do",
    "catch",
    "func",
    "init",
    "class",
    "struct",
    "actor",
    "extension",
    "enum",
    "protocol",
    "import",
    "inout",
    "some",
    "any",
    "true",
    "false",
    "nil",
    "self",
    "Self",
    "super",
    "try",
    "await",
    "as",
    "is",
    "in",
    "where",
    "while",
    "for",
    "repeat",
    "break",
    "continue",
    "defer",
    "public",
    "private",
    "internal",
    "fileprivate",
    "static",
    "final",
    "override",
    "mutating",
    "lazy",
    "weak",
    "unowned",
    "open",
];

/// Analyses one function body and returns deterministic execution facts.
///
/// The function node is located by its exact source slice, with a line/name
/// fallback. When no node matches, the neutral `BodyAnalysis::default()` is
/// returned so a partially discovered file cannot corrupt a manifest.
pub fn analyze(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
    let language: tree_sitter::Language = tree_sitter_swift::LANGUAGE.into();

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

    // Effects are classified from the whole declaration so default values and
    // inline guards are considered as well as the body.
    let (purity, permissions, timeout_ms, runtime) = classify_swift_effects(&slice);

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
        Some(body) => {
            let mut cursor = body.walk();
            let found_statements = body
                .named_children(&mut cursor)
                .find(|child| child.kind() == "statements");
            match found_statements {
                Some(statements) => {
                    let mut inner = statements.walk();
                    statements
                        .named_children(&mut inner)
                        .filter(|child| !matches!(child.kind(), "comment" | "multiline_comment"))
                        .collect()
                }
                None => Vec::new(),
            }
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

/// Whether a node kind can be the discovered function itself.
pub(super) fn is_function_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration" | "init_declaration" | "protocol_function_declaration"
    )
}

/// Finds the smallest matching function node for the discovery record.
pub(super) fn find_function_node<'tree>(
    root: Node<'tree>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Node<'tree>> {
    let mut best: Option<Node<'tree>> = None;
    visit_function_nodes(root, source, found, &mut best);
    best
}

/// Recursive half of [`find_function_node`].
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
        let same_name = node
            .child_by_field_name("name")
            .map(|name| node_text(name, source))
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

/// Returns the `function_body` wrapper of a declaration, if present.
pub(super) fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body);
    }
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "function_body");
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

/// Builds one ordered step plus the raw callee names encountered in it.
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

    let step = Step {
        input_ids: Vec::new(),
        id: format!("step-{}", index),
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

/// Collects the deterministic fields of one top-level statement.
pub(super) fn statement_facts(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    error_sites: &[ThrowSite],
) -> StatementFacts {
    let code = normalize_line(&node_text(statement, source));
    let kind = match statement.kind() {
        "if_statement" | "guard_statement" | "switch_statement" | "do_statement" => {
            StepKind::Branch
        }
        "control_transfer_statement"
            if node_text(statement, source)
                .trim_start()
                .starts_with("return") =>
        {
            StepKind::Return
        }
        _ => {
            if has_call(statement) {
                StepKind::Call
            } else {
                StepKind::Transform
            }
        }
    };

    let assigned_name = assigned_name(statement, source);
    let declared_type = assigned_name
        .as_deref()
        .and_then(|name| declared_type(statement, source, found, name));

    let condition_node = statement
        .child_by_field_name("condition")
        .or_else(|| statement.child_by_field_name("expr"));
    let condition = condition_node
        .map(|node| normalize_line(&node_text(node, source)))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| {
            if statement.kind() == "do_statement" {
                "catch".to_owned()
            } else {
                "condition".to_owned()
            }
        });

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

/// Name written by a local declaration or assignment, if any.
pub(super) fn assigned_name(statement: Node<'_>, source: &str) -> Option<String> {
    let node = if statement.kind() == "property_declaration" {
        statement.child_by_field_name("name")
    } else if statement.kind() == "assignment" {
        statement.child_by_field_name("target")
    } else {
        None
    }?;
    let text = normalize_line(&node_text(node, source));
    (!text.is_empty()).then_some(text)
}

/// Declared or conservatively inferred type label for a local binding.
pub(super) fn declared_type(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    name: &str,
) -> Option<String> {
    let annotated = {
        let mut cursor = statement.walk();
        let found = statement
            .named_children(&mut cursor)
            .find(|child| child.kind() == "type_annotation")
            .and_then(|annotation| {
                annotation
                    .child_by_field_name("type")
                    .map(|type_node| normalize_line(&node_text(type_node, source)))
            })
            .filter(|text| !text.is_empty());
        found
    };
    if let Some(annotation) = annotated {
        return Some(format!("{}: {}", name, annotation));
    }
    let value = statement
        .child_by_field_name("value")
        .or_else(|| statement.child_by_field_name("result"));
    let inferred = value
        .map(|node| infer_type(node, source, found))
        .unwrap_or_else(|| "unknown".to_owned());
    Some(format!("{}: {}", name, inferred))
}

/// Infer a display type from a literal, a known parameter or a call.
pub(super) fn infer_type(value: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    match value.kind() {
        "line_string_literal" | "multi_line_string_literal" | "raw_string_literal" => {
            "String".to_owned()
        }
        "integer_literal" => "Int".to_owned(),
        "real_literal" => "Double".to_owned(),
        "boolean_literal" => "Bool".to_owned(),
        "nil_literal" => "nil".to_owned(),
        "simple_identifier" => {
            let text = node_text(value, source);
            found
                .parameters
                .iter()
                .find(|parameter| parameter.name == text && !parameter.type_.is_empty())
                .map(|parameter| parameter.type_.clone())
                .unwrap_or_else(|| "unknown".to_owned())
        }
        _ => "unknown".to_owned(),
    }
}
