use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Whether any call expression occurs below this node, excluding nested callables.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if is_call_kind(node.kind()) {
        return true;
    }
    if OPAQUE_KINDS.contains(&node.kind()) {
        return false;
    }
    let mut cursor = node.walk();
    // Bind the consumer for the same reason as `function_body`: the iterator
    // temporary must be dropped before the cursor goes out of scope.
    let found = node
        .named_children(&mut cursor)
        .any(|child| has_call(child));
    found
}

/// Java AST kinds that invoke a callable: a method call or a constructor call.
pub(super) fn is_call_kind(kind: &str) -> bool {
    matches!(kind, "method_invocation" | "object_creation_expression")
}

/// All call expressions below a node, as `(start byte, bare callee name)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}

/// Recursive half of [`collect_calls`].
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if OPAQUE_KINDS.contains(&node.kind()) {
        return;
    }
    if is_call_kind(node.kind()) {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_calls(child, source, out);
    }
}

/// Bare name of a call target: `a.b.c(...)` reports `c`, `new p.T()` reports `T`.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = if call.kind() == "object_creation_expression" {
        call.child_by_field_name("type")?
    } else {
        call.child_by_field_name("name")
            .or_else(|| call.named_child(0))?
    };
    let text = bare_name(&node_text(target, source));
    (!text.is_empty()).then_some(text)
}

/// Reduce a type or method path to its last identifier, dropping generics.
pub(super) fn bare_name(text: &str) -> String {
    let mut name = text.trim();
    if let Some(index) = name.find('<') {
        name = &name[..index];
    }
    if let Some(index) = name.rfind('.') {
        name = &name[index + 1..];
    }
    name.trim().to_owned()
}

/// Referenced names of a statement, de-duplicated in first-seen source order.
pub(super) fn collect_inputs(statement: Node<'_>, source: &str) -> Vec<String> {
    let mut ordered = Vec::new();
    visit_inputs(statement, source, &mut ordered);
    ordered.sort_by_key(|(byte, _)| *byte);
    let mut names = Vec::new();
    for (_, name) in ordered {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Recursive half of [`collect_inputs`]; declarations and callee names are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "line_comment"
        | "block_comment"
        | "type_identifier"
        | "generic_type"
        | "array_type"
        | "integral_type"
        | "floating_point_type"
        | "boolean_type"
        | "void_type"
        | "type_arguments" => return,
        "local_variable_declaration" | "field_declaration" => {
            // Only the initializer reads values; the declared type is not an input.
            let mut cursor = node.walk();
            for declarator in node.named_children(&mut cursor) {
                if declarator.kind() == "variable_declarator" {
                    if let Some(value) = declarator.child_by_field_name("value") {
                        visit_inputs(value, source, out);
                    }
                }
            }
            return;
        }
        "method_invocation" => {
            if let Some(object) = node.child_by_field_name("object") {
                visit_inputs(object, source, out);
            }
            if let Some(arguments) = node.child_by_field_name("arguments") {
                visit_inputs(arguments, source, out);
            }
            return;
        }
        "field_access" => {
            if let Some(object) = node.child_by_field_name("object") {
                visit_inputs(object, source, out);
            }
            if let Some(field) = node.child_by_field_name("field") {
                let text = node_text(field, source);
                if !NON_INPUT_WORDS.contains(&text.as_str()) {
                    out.push((field.start_byte(), text));
                }
            }
            return;
        }
        "identifier" => {
            let text = node_text(node, source);
            if !NON_INPUT_WORDS.contains(&text.as_str()) {
                out.push((node.start_byte(), text));
            }
            return;
        }
        _ => {}
    }
    if OPAQUE_KINDS.contains(&node.kind()) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_inputs(child, source, out);
    }
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

/// The condition of a branch, or a deterministic fallback when none is named.
pub(super) fn branch_condition(statement: Node<'_>, source: &str) -> String {
    let node = match statement.child_by_field_name("condition") {
        Some(node) => node,
        None => return "condition".to_owned(),
    };
    let text = normalize_line(&node_text(node, source));
    if text.is_empty() {
        "condition".to_owned()
    } else {
        text
    }
}

/// First assignment target and its declared or inferred display type.
pub(super) fn first_declaration(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Declaration> {
    match statement.kind() {
        "local_variable_declaration" => {
            let type_ = statement
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, source)))
                .filter(|text| !text.is_empty());
            let mut cursor = statement.walk();
            let declarator = statement
                .children_by_field_name("declarator", &mut cursor)
                .next()?;
            let name = declarator
                .child_by_field_name("name")
                .map(|name| normalize_line(&node_text(name, source)))
                .filter(|name| !name.is_empty())?;
            let inferred = declarator
                .child_by_field_name("value")
                .map(|value| normalize_line(&node_text(value, source)))
                .map(|text| infer_java_type(&text, found));
            Some(Declaration {
                name,
                type_: type_.or(inferred),
            })
        }
        "expression_statement" | "assignment_expression" => {
            let assignment = if statement.kind() == "assignment_expression" {
                statement
            } else {
                statement.named_child(0)?
            };
            if assignment.kind() != "assignment_expression" {
                return None;
            }
            let name = assignment
                .child_by_field_name("left")
                .map(|left| normalize_line(&node_text(left, source)))
                .filter(|name| !name.is_empty())?;
            let type_ = assignment
                .child_by_field_name("right")
                .map(|right| normalize_line(&node_text(right, source)))
                .map(|text| infer_java_type(&text, found));
            Some(Declaration { name, type_ })
        }
        _ => None,
    }
}

/// Conservative display type inferred from a literal or a declared parameter.
pub(super) fn infer_java_type(text: &str, found: &DiscoveredFn) -> String {
    if text.starts_with('"') {
        return "String".to_owned();
    }
    match text {
        "true" | "false" => return "boolean".to_owned(),
        "null" => return "null".to_owned(),
        _ => {}
    }
    if !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit()) {
        return "int".to_owned();
    }
    if text.parse::<f64>().is_ok() {
        return "double".to_owned();
    }
    parameter_type(text, &found.parameters).unwrap_or_else(|| "unknown".to_owned())
}

/// Look up a declared parameter type for a simple identifier-to-identifier copy.
pub(super) fn parameter_type(name: &str, parameters: &[Parameter]) -> Option<String> {
    parameters
        .iter()
        .find(|parameter| parameter.name == name && !parameter.type_.trim().is_empty())
        .map(|parameter| parameter.type_.clone())
}

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

/// Top two lines of the contiguous `//` block directly above a statement.
pub(super) fn preceding_comments(
    source: &str,
    statement_row: usize,
) -> (Option<String>, Option<String>) {
    let lines: Vec<&str> = source.lines().collect();
    let mut block = Vec::new();
    let mut row = statement_row;
    while row > 0 {
        row -= 1;
        let line = lines.get(row).copied().unwrap_or("").trim();
        match line.strip_prefix("//") {
            Some(comment) => block.push(comment.trim().to_owned()),
            None => break,
        }
    }
    block.reverse();
    let title = block.first().map(|line| strip_numbering(line));
    let detail = block.get(1).cloned();
    (title, detail)
}

/// Remove a leading enumerator such as `1.` or `2)` from a comment line.
pub(super) fn strip_numbering(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index > 0 && index + 1 < bytes.len() && (bytes[index] == b'.' || bytes[index] == b')') {
        let rest = text[index + 1..].trim_start();
        if !rest.is_empty() {
            return rest.to_owned();
        }
    }
    text.to_owned()
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// One error site reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ErrorSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record thrown error sites in source order.
pub(super) fn collect_error_sites(body: Node<'_>, source: &str) -> Vec<ErrorSite> {
    let mut sites = Vec::new();
    visit_error_sites(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_error_sites`].
pub(super) fn visit_error_sites(node: Node<'_>, source: &str, out: &mut Vec<ErrorSite>) {
    if node.kind() == "throw_statement" {
        if let Some(code) = java_throw_code(node, source) {
            out.push(ErrorSite {
                byte: node.start_byte(),
                code,
                when: enclosing_condition(node, source),
            });
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_error_sites(child, source, out);
    }
}

/// Code carried by `throw new FunctionError("CODE")` or `throw new X("CODE")`.
pub(super) fn java_throw_code(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let expression = node.named_children(&mut cursor).next()?;
    if expression.kind() != "object_creation_expression" {
        return None;
    }
    let arguments = expression.child_by_field_name("arguments")?;
    let mut args_cursor = arguments.walk();
    let first = arguments.named_children(&mut args_cursor).next()?;
    if first.kind() != "string_literal" {
        return None;
    }
    let code = unquote(&node_text(first, source));
    if code.is_empty() {
        None
    } else {
        Some(code)
    }
}

/// Nearest enclosing `if`/`switch` condition, or a deterministic fallback.
pub(super) fn enclosing_condition(node: Node<'_>, source: &str) -> String {
    let mut current = node.parent();
    while let Some(parent) = current {
        if matches!(parent.kind(), "if_statement" | "switch_expression") {
            if let Some(condition) = parent.child_by_field_name("condition") {
                let text = normalize_line(&node_text(condition, source));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = parent.parent();
    }
    "explicit throw".to_owned()
}

/// Deduplicate error sites by code, keeping the first occurrence and its status.
pub(super) fn build_errors(sites: &[ErrorSite]) -> Vec<ErrorSpec> {
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    for site in sites {
        if !seen.insert(site.code.clone()) {
            continue;
        }
        errors.push(ErrorSpec {
            code: site.code.clone(),
            status: status_for_code(&site.code),
            when: site.when.clone(),
        });
    }
    errors
}

/// HTTP-like hint attached to a known error code.
pub(super) fn status_for_code(code: &str) -> Option<u16> {
    match code {
        "TOKEN_NOT_FOUND" | "VALIDATION_ERROR" | "INVALID_INPUT" => Some(422),
        "EMPTY_TEXT" | "EMPTY_SENTENCE" | "INSECURE_PROTOCOL" | "BAD_REQUEST" => Some(400),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------
