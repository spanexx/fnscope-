use std::collections::BTreeSet;

use fnscope_model::{step_code_hash, ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Language, Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Recursive half of [`collect_calls`].
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if node.kind() == "call_expression" {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        // Nested function bodies belong to another function, not this step.
        if matches!(
            child.kind(),
            "arrow_function"
                | "function_expression"
                | "method_definition"
                | "function_item"
                | "function_signature_item"
                | "closure_expression"
        ) {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare name of a call target: the last identifier of `a.b.c(...)` is `c`.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = call
        .child_by_field_name("function")
        .or_else(|| call.named_child(0))?;
    let mut identifiers = Vec::new();
    visit_identifiers(target, source, &mut identifiers);
    identifiers.pop()
}

/// Collects identifier texts inside a subtree, in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if matches!(
        node.kind(),
        "identifier" | "property_identifier" | "field_identifier" | "self"
    ) {
        out.push(node_text(node, source));
        return;
    }
    if node.kind() == "comment" {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_identifiers(child, source, out);
    }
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

/// Recursive half of [`collect_inputs`]; declarations and object keys are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "line_comment"
        | "block_comment"
        | "type_annotation"
        | "type_identifier"
        | "primitive_type"
        | "generic_type"
        | "reference_type"
        | "scoped_type_identifier"
        | "lifetime"
        | "type_arguments"
        | "type_parameters" => return,
        "variable_declarator" | "let_declaration" => {
            if let Some(value) = node.child_by_field_name("value") {
                visit_inputs(value, source, out);
            }
            return;
        }
        "assignment_expression" => {
            if let Some(right) = node.child_by_field_name("right") {
                visit_inputs(right, source, out);
            }
            return;
        }
        "pair" => {
            if let Some(value) = node.child_by_field_name("value") {
                visit_inputs(value, source, out);
            }
            return;
        }
        "macro_invocation" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                // The macro name is a call target, not a referenced value.
                if matches!(child.kind(), "identifier" | "scoped_identifier") {
                    continue;
                }
                visit_inputs(child, source, out);
            }
            return;
        }
        "member_expression" | "subscript_expression" | "field_expression" => {
            if member_root(node).is_some() {
                let path = normalize_line(&node_text(node, source)).replace(' ', "");
                if !path.is_empty() {
                    out.push((node.start_byte(), path));
                }
                return;
            }
        }
        "scoped_identifier" => {
            let path = normalize_line(&node_text(node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "identifier" | "field_identifier" => {
            let text = node_text(node, source);
            if !NON_INPUT_WORDS.contains(&text.as_str()) {
                out.push((node.start_byte(), text));
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_inputs(child, source, out);
    }
}

/// Leftmost identifier of a member/subscript chain, if there is one.
pub(super) fn member_root(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node
        .child_by_field_name("object")
        .or_else(|| node.child_by_field_name("value"))?;
    loop {
        match current.kind() {
            "identifier" | "self" | "super" | "crate" => return Some(current),
            "member_expression"
            | "subscript_expression"
            | "parenthesized_expression"
            | "field_expression" => {
                current = current
                    .child_by_field_name("object")
                    .or_else(|| current.child_by_field_name("value"))
                    .or_else(|| current.named_child(0))?;
            }
            _ => return None,
        }
    }
}

// ---------------------------------------------------------------------------
// Declarations and types
// ---------------------------------------------------------------------------

/// First declarator of a `const`/`let`/`var` statement, if any.
pub(super) fn first_declarator(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "let_declaration" {
        return Some(node); // this grammar stores the pattern and type on the statement
    }
    if !matches!(node.kind(), "variable_declaration" | "lexical_declaration") {
        return None;
    }
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "variable_declarator");
    found
}

/// Annotated type when present, otherwise a conservative inference from the value.
pub(super) fn declared_type(
    declarator: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<String> {
    let name = declarator
        .child_by_field_name("name")
        .or_else(|| declarator.child_by_field_name("pattern"))
        .map(|node| normalize_line(&node_text(node, source)))
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }

    let annotated = declarator
        .child_by_field_name("type")
        .map(|node| {
            normalize_line(&node_text(node, source))
                .trim_start_matches(':')
                .trim()
                .to_owned()
        })
        .filter(|text| !text.is_empty());
    if let Some(annotation) = annotated {
        return Some(format!("{}: {}", name, annotation));
    }

    let inferred = declarator
        .child_by_field_name("value")
        .map(|value| infer_type(value, source, found))
        .unwrap_or_else(|| "unknown".to_owned());
    Some(format!("{}: {}", name, inferred))
}

/// Infers a display type from a literal, arithmetic expression or parameter type.
pub(super) fn infer_type(value: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    match value.kind() {
        "string" | "template_string" | "string_literal" => "string".to_owned(),
        "number" | "integer_literal" => "number".to_owned(),
        "float_literal" => "f64".to_owned(),
        "char_literal" => "char".to_owned(),
        "true" | "false" => "boolean".to_owned(),
        "null" => "null".to_owned(),
        "regex" => "RegExp".to_owned(),
        "array" => "unknown[]".to_owned(),
        "object" | "object_pattern" => "object".to_owned(),
        "arrow_function" | "function_expression" | "function_declaration" => "function".to_owned(),
        "binary_expression" => {
            let operator = value
                .child_by_field_name("operator")
                .map(|node| node_text(node, source))
                .unwrap_or_default();
            if NUMBER_OPERATORS.contains(&operator.as_str()) {
                "number".to_owned()
            } else if matches!(
                operator.as_str(),
                "==" | "===" | "!=" | "!==" | "<" | ">" | "<=" | ">="
            ) {
                "boolean".to_owned()
            } else {
                "unknown".to_owned()
            }
        }
        "unary_expression" => {
            let operator = node_text(value, source);
            if operator.trim_start().starts_with('!') {
                "boolean".to_owned()
            } else {
                "number".to_owned()
            }
        }
        "new_expression" => "object".to_owned(),
        "identifier" => parameter_type(&node_text(value, source), &found.parameters)
            .unwrap_or_else(|| "unknown".to_owned()),
        _ => "unknown".to_owned(),
    }
}

/// Looks up a declared parameter type for simple identifier-to-identifier copies.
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
        let comment = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//!"))
            .or_else(|| line.strip_prefix("//"));
        match comment {
            Some(comment) => block.push(comment.trim().to_owned()),
            None => break,
        }
    }
    block.reverse();
    let title = block.first().map(|line| strip_numbering(line));
    let detail = block.get(1).cloned();
    (title, detail)
}

/// Removes a leading enumerator such as `1.` or `2)` from a comment line.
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

/// One throw statement reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ThrowSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walks every descendant of the body and records throw statements in source order.
pub(super) fn collect_throw_sites(body: Node<'_>, source: &str) -> Vec<ThrowSite> {
    let mut sites = Vec::new();
    visit_throws(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_throw_sites`].
pub(super) fn visit_throws(node: Node<'_>, source: &str, out: &mut Vec<ThrowSite>) {
    if node.kind() == "throw_statement" {
        let code = throw_code(node, source);
        let when = enclosing_condition(node, source);
        out.push(ThrowSite {
            byte: node.start_byte(),
            code,
            when,
        });
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_throws(child, source, out);
    }
}

/// Extracts the error code from `new FunctionError('CODE')`, `new Error('CODE')`
/// or a bare string literal, falling back to `THROW`.
pub(super) fn throw_code(throw: Node<'_>, source: &str) -> String {
    let argument = throw.named_child(0);
    match argument {
        Some(node) if node.kind() == "string" || node.kind() == "template_string" => {
            unquote(&node_text(node, source))
        }
        Some(node) => first_string(node, source).unwrap_or_else(|| "THROW".to_owned()),
        None => "THROW".to_owned(),
    }
}

/// First string literal inside a subtree, using source order for determinism.
pub(super) fn first_string(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "string" || node.kind() == "template_string" {
        return Some(unquote(&node_text(node, source)));
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(code) = first_string(child, source) {
            return Some(code);
        }
    }
    None
}

/// Removes surrounding quotes from a literal's source text.
pub(super) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2
        && matches!(bytes[0], b'\'' | b'"' | b'`')
        && bytes[bytes.len() - 1] == bytes[0]
    {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

/// Nearest enclosing `if` condition, or `explicit throw` for an unguarded throw.
pub(super) fn enclosing_condition(throw: Node<'_>, source: &str) -> String {
    let mut current = throw.parent();
    while let Some(node) = current {
        if matches!(node.kind(), "if_statement" | "if_expression") {
            if let Some(condition) = node.child_by_field_name("condition") {
                let text = normalize_line(&node_text(condition, source));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = node.parent();
    }
    "explicit throw".to_owned()
}

/// Deduplicates throw sites by code, keeping the first occurrence and its status.
pub(super) fn build_errors(sites: &[ThrowSite]) -> Vec<ErrorSpec> {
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
