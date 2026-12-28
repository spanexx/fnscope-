use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::kotlin::kotlin_language;
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// All call expressions below a node, as `(start byte, bare callee name)` pairs.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}

/// Recursive half of [`collect_calls`].
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if node.kind() == "call_expression" {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    for child in children_vec(node) {
        if matches!(
            child.kind(),
            "function_declaration"
                | "lambda_literal"
                | "anonymous_function"
                | "class_declaration"
                | "object_declaration"
        ) {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare name of a call target: the last identifier of `a.b.c(...)` is `c`.
///
/// A trailing lambda makes `require(x) { "CODE" }` an outer `call_expression`
/// whose first child is the inner `call_expression`, not the `require`
/// identifier. Descend such wrappers instead of collecting every identifier in
/// the callee subtree: the old code reported `x` and lost the guard's error site.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let mut target = children_vec(call).into_iter().next()?;
    loop {
        if matches!(
            target.kind(),
            "expression" | "primary_expression" | "index_expression" | "annotated_expression"
        ) || target.kind() == "call_expression"
        {
            target = children_vec(target).into_iter().next()?;
            continue;
        }
        if target.kind() == "identifier" {
            return Some(normalize_line(&node_text(target, source)));
        }
        let mut identifiers = Vec::new();
        visit_identifiers(target, source, &mut identifiers);
        return identifiers.pop();
    }
}

/// Collect identifier texts inside a subtree, in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if node.kind() == "identifier" {
        out.push(node_text(node, source));
        return;
    }
    if matches!(
        node.kind(),
        "function_declaration" | "lambda_literal" | "anonymous_function" | "comment"
    ) {
        return;
    }
    for child in children_vec(node) {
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

/// Recursive half of [`collect_inputs`]; declarations and type names are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "line_comment"
        | "block_comment"
        | "type"
        | "user_type"
        | "nullable_type"
        | "non_nullable_type"
        | "parenthesized_type"
        | "function_type"
        | "type_arguments"
        | "function_declaration"
        | "lambda_literal"
        | "anonymous_function" => return,
        "identifier" => {
            let text = node_text(node, source);
            if !NON_INPUT_WORDS.contains(&text.as_str()) {
                out.push((node.start_byte(), text));
            }
            return;
        }
        _ => {}
    }
    for child in children_vec(node) {
        visit_inputs(child, source, out);
    }
}

// ---------------------------------------------------------------------------
// Declarations and branches
// ---------------------------------------------------------------------------

/// The condition of a branch, or a deterministic fallback when none is named.
pub(super) fn branch_condition(statement: Node<'_>, source: &str) -> String {
    let children = children_vec(statement);
    let node = match statement.kind() {
        "if_expression" => statement.child_by_field_name("condition"),
        "when_expression" => children
            .iter()
            .find(|child| child.kind() == "when_subject")
            .copied(),
        _ => None,
    };
    match node {
        Some(node) => {
            let text = normalize_line(&node_text(node, source));
            if text.is_empty() {
                "condition".to_owned()
            } else {
                text
            }
        }
        None if statement.kind() == "try_expression" => "exception".to_owned(),
        None => "condition".to_owned(),
    }
}

/// First assignment target and its declared or inferred display type.
pub(super) fn first_declaration(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Declaration> {
    match statement.kind() {
        "property_declaration" => {
            let variable = children_vec(statement)
                .into_iter()
                .find(|child| child.kind() == "variable_declaration")?;
            let name = declared_name(variable, source);
            if name.is_empty() {
                return None;
            }
            let annotated = children_vec(variable)
                .into_iter()
                .find(|child| {
                    matches!(
                        child.kind(),
                        "type"
                            | "user_type"
                            | "nullable_type"
                            | "non_nullable_type"
                            | "function_type"
                    )
                })
                .map(|child| normalize_line(&node_text(child, source)));
            let inferred = infer_kotlin_type(&node_text(statement, source), found);
            Some(Declaration {
                name,
                type_: annotated.or(inferred),
            })
        }
        "assignment" => {
            let name = declared_name(statement, source);
            if name.is_empty() {
                return None;
            }
            Some(Declaration { name, type_: None })
        }
        _ => None,
    }
}

/// Conservative display type inferred from a literal or a declared parameter.
pub(super) fn infer_kotlin_type(text: &str, found: &DiscoveredFn) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.starts_with('"') {
        return Some("String".to_owned());
    }
    if matches!(trimmed, "true" | "false") {
        return Some("Boolean".to_owned());
    }
    if trimmed.chars().all(|ch| ch.is_ascii_digit()) && !trimmed.is_empty() {
        return Some("Int".to_owned());
    }
    found
        .parameters
        .iter()
        .find(|parameter| trimmed.contains(parameter.name.as_str()))
        .map(|parameter| parameter.type_.clone())
}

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
    let mut index = 0usize;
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

/// Which Kotlin construct produced an error fact, used for the `when` fallback.
#[derive(Clone, Copy)]
pub(super) enum ErrorKind {
    Throw,
    Guard,
}

/// One error site reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ErrorSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record error sites in source order.
pub(super) fn collect_error_sites(body: Node<'_>, source: &str) -> Vec<ErrorSite> {
    let mut sites = Vec::new();
    visit_error_sites(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_error_sites`].
pub(super) fn visit_error_sites(node: Node<'_>, source: &str, out: &mut Vec<ErrorSite>) {
    let found = match node.kind() {
        "throw_expression" => throw_code(node, source).map(|code| (code, ErrorKind::Throw)),
        "call_expression" | "constructor_invocation" => guard_call(node, source),
        _ => None,
    };
    if let Some((code, kind)) = found {
        out.push(ErrorSite {
            byte: node.start_byte(),
            code,
            when: enclosing_condition(node, source, kind),
        });
    }
    for child in children_vec(node) {
        visit_error_sites(child, source, out);
    }
}

/// Code carried by `throw X("CODE")`.
pub(super) fn throw_code(node: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(node, source);
    if !text.trim_start().starts_with("throw") {
        return None;
    }
    first_string_literal(node, source)
}

/// Code carried by `require("CODE")` / `check("CODE")` guards.
pub(super) fn guard_call(node: Node<'_>, source: &str) -> Option<(String, ErrorKind)> {
    let callee = callee_bare_name(node, source).unwrap_or_default();
    let trimmed = node_text(node, source);
    let trimmed = trimmed.trim_start();
    let by_name = matches!(
        callee.as_str(),
        "require" | "check" | "requireNotNull" | "checkNotNull"
    );
    // A trailing lambda can wrap the guard in an extra `call_expression`, so
    // also accept the literal keyword at the start of the call's own text.
    let by_text = ["require(", "check(", "requireNotNull(", "checkNotNull("]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix));
    if !by_name && !by_text {
        return None;
    }
    // Kotlin guards often put the message in a trailing lambda, so search the
    // whole call subtree rather than only direct arguments.
    first_string_literal(node, source).map(|code| (code, ErrorKind::Guard))
}

/// First quoted string literal found below a node, in source order.
pub(super) fn first_string_literal(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "string_literal" {
        let code = unquote(&node_text(node, source));
        if !code.is_empty() {
            return Some(code);
        }
    }
    for child in children_vec(node) {
        if let Some(code) = first_string_literal(child, source) {
            return Some(code);
        }
    }
    None
}

/// Strip surrounding quotes from a Kotlin string literal.
pub(super) fn unquote(text: &str) -> String {
    let text = text.trim();
    if text.len() >= 2 && (text.starts_with('"') && text.ends_with('"')) {
        return text[1..text.len() - 1].to_owned();
    }
    text.to_owned()
}

/// Nearest enclosing `if`/`when` condition, or a kind-specific deterministic fallback.
pub(super) fn enclosing_condition(node: Node<'_>, source: &str, kind: ErrorKind) -> String {
    let mut current = node.parent();
    while let Some(parent) = current {
        if matches!(parent.kind(), "if_expression" | "when_expression") {
            let text = branch_condition(parent, source);
            if !text.is_empty() && text != "condition" {
                return text;
            }
        }
        current = parent.parent();
    }
    match kind {
        ErrorKind::Throw => "explicit throw".to_owned(),
        ErrorKind::Guard => "guard check".to_owned(),
    }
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
        "EMPTY_TEXT" | "EMPTY_SENTENCE" | "BAD_REQUEST" => Some(400),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------
