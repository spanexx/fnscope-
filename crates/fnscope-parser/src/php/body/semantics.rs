use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Infer a binary expression's type from its operator and operand types.
pub(super) fn infer_binary_type(node: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    let operator = node
        .child_by_field_name("operator")
        .map(|op| normalize_line(&node_text(&op, source)))
        .unwrap_or_default();
    if operator == "." {
        return "string".to_owned();
    }
    if super::super::is_comparison_operator(&operator) {
        return "bool".to_owned();
    }
    let left = node.child_by_field_name("left");
    let right = node.child_by_field_name("right");
    let left_type = left
        .map(|inner| infer_type(inner, source, found))
        .unwrap_or_default();
    if operator == "??" {
        return if left_type.is_empty() || left_type == "unknown" {
            right
                .map(|inner| infer_type(inner, source, found))
                .unwrap_or_else(|| "unknown".to_owned())
        } else {
            left_type
        };
    }
    let right_type = right
        .map(|inner| infer_type(inner, source, found))
        .unwrap_or_default();
    match (left_type.as_str(), right_type.as_str()) {
        ("float", _) | (_, "float") => "float".to_owned(),
        ("int", _) | (_, "int") => "int".to_owned(),
        (left, right) if !left.is_empty() && left == right => left.to_owned(),
        _ => "unknown".to_owned(),
    }
}

/// Infer a unary operator's type: `!` is boolean, other operators keep the operand type.
pub(super) fn infer_unary_type(node: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    let operator = node
        .child_by_field_name("operator")
        .map(|op| normalize_line(&node_text(&op, source)))
        .unwrap_or_default();
    if operator == "!" {
        return "bool".to_owned();
    }
    let argument = node
        .child_by_field_name("argument")
        .or_else(|| node.named_child(0));
    argument
        .map(|inner| infer_type(inner, source, found))
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Infer through a `parenthesized_expression` or `@` suppression wrapper.
pub(super) fn infer_wrapped_type(node: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    let mut cursor = node.walk();
    // Bind the consumer so the iterator borrowing `cursor` is dropped first.
    let inner = node.named_children(&mut cursor).next();
    match inner {
        Some(child) => infer_type(child, source, found),
        None => "unknown".to_owned(),
    }
}

/// Infer an explicit PHP cast's target type from its `cast_type` field.
pub(super) fn infer_cast_type(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("type")
        .map(|cast| normalize_line(&node_text(&cast, source)))
        .map(|text| {
            let target = strip_outer_parens(&text);
            match target.as_str() {
                "int" | "integer" => "int".to_owned(),
                "float" | "double" | "real" => "float".to_owned(),
                "bool" | "boolean" => "bool".to_owned(),
                "string" | "binary" => "string".to_owned(),
                "array" => "array".to_owned(),
                "object" => "object".to_owned(),
                other => other.to_owned(),
            }
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// First named child of a node that is not a wrapper, as normalized text.
pub(super) fn first_expression_text(node: Node<'_>, source: &str) -> String {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "arguments" {
            return normalize_line(&node_text(&child, source));
        }
    }
    "unknown".to_owned()
}

/// Look up a declared parameter type for simple variable-to-variable copies.
pub(super) fn parameter_type(name: &str, parameters: &[Parameter]) -> Option<String> {
    parameters
        .iter()
        .find(|parameter| parameter.name == name && !parameter.type_.trim().is_empty())
        .map(|parameter| parameter.type_.clone())
}

/// Condition of an `if`/`switch`/loop, with one layer of parentheses removed.
pub(super) fn condition_text(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("condition")
        .map(|node| strip_outer_parens(&normalize_line(&node_text(&node, source))))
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

/// Whether the assignment's right-hand side contains a call expression.
pub(super) fn right_has_call(node: Node<'_>) -> bool {
    node.child_by_field_name("right")
        .map(|right| has_call(right))
        .unwrap_or(false)
}

/// Whether any call expression occurs below a node, excluding nested declarations.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if is_call(node) {
        return true;
    }
    let mut cursor = node.walk();
    // Bind the consumer so the iterator borrowing `cursor` is dropped first.
    let found = node.named_children(&mut cursor).any(|child| {
        !matches!(
            child.kind(),
            "function_definition"
                | "method_declaration"
                | "anonymous_function"
                | "arrow_function"
                | "class_declaration"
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

/// Recursive half of [`collect_calls`]; nested declarations belong to another body.
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if is_call(node) {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "function_definition"
                | "method_declaration"
                | "anonymous_function"
                | "arrow_function"
                | "class_declaration"
        ) {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare callee of a PHP call: the last identifier before its `arguments` child.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = call
        .child_by_field_name("function")
        .or_else(|| call.child_by_field_name("name"))
        .unwrap_or(call);
    let mut names = Vec::new();
    collect_callee_identifiers(target, source, &mut names);
    names.last().cloned()
}

/// Identifiers of a callee expression, stopping at the `arguments` wrapper.
pub(super) fn collect_callee_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if node.kind() == "arguments" {
        return;
    }
    match node.kind() {
        "name" => {
            out.push(node_text(&node, source));
            return;
        }
        "variable_name" => {
            if let Some(inner) = node.named_child(0) {
                out.push(node_text(&inner, source));
            }
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_callee_identifiers(child, source, out);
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

/// Recursive half of [`collect_inputs`]; literals and assignment targets are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment" | "text" | "php_tag" | "string" | "encapsed_string" | "integer" | "float"
        | "boolean" | "null" | "type" => return,
        "assignment_expression" | "augmented_assignment_expression" => {
            if let Some(right) = node.child_by_field_name("right") {
                visit_inputs(right, source, out);
            }
            return;
        }
        "variable_name" => {
            let text = node_text(&node, source);
            let bare = text.trim().trim_start_matches('$').trim();
            if !bare.is_empty() && bare != "this" && !NON_INPUT_WORDS.contains(&bare) {
                out.push((node.start_byte(), bare.to_owned()));
            }
            return;
        }
        "name" => {
            let text = node_text(&node, source);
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

/// Top two contiguous `//` lines directly above a statement.
pub(super) fn preceding_slash_comments(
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

/// One `throw` expression reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ThrowSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record `throw` sites in source order.
pub(super) fn collect_throw_sites(body: Node<'_>, source: &str) -> Vec<ThrowSite> {
    let mut sites = Vec::new();
    visit_throws(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_throw_sites`].
pub(super) fn visit_throws(node: Node<'_>, source: &str, out: &mut Vec<ThrowSite>) {
    if node.kind() == "throw_expression" {
        if let Some(code) = throw_code(node, source) {
            out.push(ThrowSite {
                byte: node.start_byte(),
                code,
                when: enclosing_condition(node, source),
            });
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_throws(child, source, out);
    }
}

/// Code carried by `throw new X("CODE")` or by a bare `throw new X`.
pub(super) fn throw_code(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(code) = first_string(node, source) {
        return Some(code);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "object_creation_expression" {
            let text = first_expression_text(child, source);
            let last = text.rsplit('\\').next().unwrap_or(&text).trim().to_owned();
            if !last.is_empty() {
                return Some(last);
            }
        }
    }
    None
}

/// First string literal inside a subtree, using source order for determinism.
pub(super) fn first_string(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "string" | "encapsed_string" | "heredoc" | "nowdoc"
    ) {
        return Some(unquote(&node_text(&node, source)));
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(code) = first_string(child, source) {
            return Some(code);
        }
    }
    None
}

/// Nearest enclosing `if` / `elseif` condition, or `explicit throw`.
pub(super) fn enclosing_condition(throw: Node<'_>, source: &str) -> String {
    let mut current = throw.parent();
    while let Some(node) = current {
        if matches!(node.kind(), "if_statement" | "else_if_clause") {
            if let Some(condition) = node.child_by_field_name("condition") {
                let text = strip_outer_parens(&normalize_line(&node_text(&condition, source)));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = node.parent();
    }
    "explicit throw".to_owned()
}
