use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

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

/// Shorten a condition for human-readable labels without cutting mid-word badly.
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

/// Whether any call or constructor invocation occurs below this node.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if matches!(node.kind(), "call_expression" | "constructor_expression") {
        return true;
    }
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).any(|child| {
        !matches!(child.kind(), "function_declaration" | "lambda_literal") && has_call(child)
    });
    found
}

/// All call expressions below a node as `(start byte, bare callee)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}

/// Recursive half of [`collect_calls`].
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if matches!(node.kind(), "call_expression" | "constructor_expression") {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        // A closure's calls belong to the closure, not the enclosing step.
        if matches!(child.kind(), "function_declaration" | "lambda_literal") {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare name of a call target: the last identifier of `a.b.c(...)` is `c`.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = if call.kind() == "constructor_expression" {
        call.child_by_field_name("constructed_type")?
    } else {
        let mut cursor = call.walk();
        let target = call.named_children(&mut cursor).next()?;
        target
    };
    let mut identifiers = Vec::new();
    visit_identifiers(target, source, &mut identifiers);
    identifiers.pop()
}

/// Collect identifier texts inside a subtree, in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if matches!(
        node.kind(),
        "simple_identifier" | "type_identifier" | "field_identifier" | "identifier"
    ) {
        out.push(node_text(node, source));
        return;
    }
    if matches!(node.kind(), "comment" | "multiline_comment") {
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

/// Recursive half of [`collect_inputs`]; declarations and type text are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "multiline_comment"
        | "type_annotation"
        | "type_identifier"
        | "user_type"
        | "optional_type"
        | "array_type"
        | "dictionary_type"
        | "function_type"
        | "metatype"
        | "type_arguments"
        | "type_parameters"
        | "type_modifiers"
        | "parameter_modifiers"
        | "attribute"
        | "value_argument_label" => return,
        "property_declaration" => {
            if let Some(value) = node.child_by_field_name("value") {
                visit_inputs(value, source, out);
            }
            return;
        }
        "assignment" => {
            if let Some(result) = node.child_by_field_name("result") {
                visit_inputs(result, source, out);
            }
            return;
        }
        "navigation_expression" => {
            let path = normalize_line(&node_text(node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "simple_identifier" | "field_identifier" => {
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

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

/// Top two `//` lines of the contiguous block directly above a statement.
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

/// One throw site reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ThrowSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record throws in source order.
pub(super) fn collect_throw_sites(body: Node<'_>, source: &str) -> Vec<ThrowSite> {
    let mut sites = Vec::new();
    visit_throws(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_throw_sites`].
pub(super) fn visit_throws(node: Node<'_>, source: &str, out: &mut Vec<ThrowSite>) {
    if node.kind() == "control_transfer_statement" {
        let mut cursor = node.walk();
        let throws = node
            .named_children(&mut cursor)
            .any(|child| child.kind() == "throw_keyword");
        if throws {
            if let Some(code) = throw_code(node, source) {
                out.push(ThrowSite {
                    byte: node.start_byte(),
                    code,
                    when: enclosing_condition(node, source),
                });
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_throws(child, source, out);
    }
}

/// Error code carried by `throw X.code`, `throw Error(code: "CODE")` or a literal.
pub(super) fn throw_code(control: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = control.walk();
    let expression = control
        .named_children(&mut cursor)
        .find(|child| child.kind() != "throw_keyword")?;
    match expression.kind() {
        "call_expression" | "constructor_expression" => {
            labeled_code(expression, source).or_else(|| callee_bare_name(expression, source))
        }
        "navigation_expression" => {
            let mut identifiers = Vec::new();
            visit_identifiers(expression, source, &mut identifiers);
            identifiers.pop()
        }
        "line_string_literal" | "multi_line_string_literal" | "raw_string_literal" => {
            Some(unquote(&node_text(expression, source)))
        }
        "simple_identifier" => Some(node_text(expression, source)),
        _ => first_string_or_identifier(expression, source),
    }
}

/// Code from the `code:` argument of a thrown error object, if present.
pub(super) fn labeled_code(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "value_argument" {
        let name = node
            .child_by_field_name("name")
            .map(|label| node_text(label, source))
            .unwrap_or_default();
        if name.trim() == "code" {
            if let Some(value) = node.child_by_field_name("value") {
                if matches!(
                    value.kind(),
                    "line_string_literal" | "multi_line_string_literal" | "raw_string_literal"
                ) {
                    return Some(unquote(&node_text(value, source)));
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(code) = labeled_code(child, source) {
            return Some(code);
        }
    }
    None
}

/// First string literal or bare identifier inside a thrown expression.
pub(super) fn first_string_or_identifier(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "line_string_literal" | "multi_line_string_literal" | "raw_string_literal"
    ) {
        return Some(unquote(&node_text(node, source)));
    }
    if node.kind() == "simple_identifier" {
        return Some(node_text(node, source));
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(code) = first_string_or_identifier(child, source) {
            return Some(code);
        }
    }
    None
}

/// Nearest enclosing `guard`/`if` condition, or `explicit throw` for a bare throw.
pub(super) fn enclosing_condition(throw: Node<'_>, source: &str) -> String {
    let mut current = throw.parent();
    while let Some(node) = current {
        if matches!(node.kind(), "guard_statement" | "if_statement") {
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

/// De-duplicate throw sites by code, keeping the first occurrence and status.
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

/// HTTP-like hint attached to a known error code.
pub(super) fn status_for_code(code: &str) -> Option<u16> {
    match code {
        "TOKEN_NOT_FOUND" | "VALIDATION_ERROR" | "INVALID_INPUT" => Some(422),
        "EMPTY_TEXT" | "EMPTY_SENTENCE" | "INSECURE_PROTOCOL" | "BAD_REQUEST" | "invalid" => {
            Some(400)
        }
        "RATE_LIMITED" => Some(429),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

/// Remove surrounding quotes from a literal's source text.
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

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------
