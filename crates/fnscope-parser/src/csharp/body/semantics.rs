use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::super::discover::value_after_equals;

use super::analysis::*;
use super::effects::*;

/// Display type of an assigned name: declared annotation, or inferred from a parameter.
pub(super) fn declared_type(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
    assigned_name: Option<&str>,
) -> Option<String> {
    let name = assigned_name?;
    match statement.kind() {
        "local_declaration_statement" => {
            let mut cursor = statement.walk();
            let declaration = statement
                .named_children(&mut cursor)
                .find(|child| child.kind() == "variable_declaration")?;
            let type_ = declaration
                .child_by_field_name("type")
                .map(|node| node_text(&node, source).trim().to_owned())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "var".to_owned());
            if type_ != "var" {
                return Some(format!("{name}: {type_}"));
            }
            let declarator = declaration.named_child(0)?;
            let value = value_after_equals(declarator)?;
            let inferred = infer_type(value, source, found);
            Some(format!("{name}: {inferred}"))
        }
        "expression_statement" => Some(name.to_owned()),
        _ => None,
    }
}

/// Infer a display type from a literal or a parameter's declared type.
pub(super) fn infer_type(value: Node<'_>, source: &str, found: &DiscoveredFn) -> String {
    match value.kind() {
        "string_literal" | "verbatim_string_literal" | "raw_string_literal" => "string".to_owned(),
        "integer_literal" => "int".to_owned(),
        "real_literal" => "double".to_owned(),
        "boolean_literal" => "bool".to_owned(),
        "null_literal" => "null".to_owned(),
        "identifier" => parameter_type(&node_text(&value, source), &found.parameters)
            .unwrap_or_else(|| "unknown".to_owned()),
        _ => "unknown".to_owned(),
    }
}

/// Look up a declared parameter type for identifier-to-identifier copies.
pub(super) fn parameter_type(name: &str, parameters: &[Parameter]) -> Option<String> {
    parameters
        .iter()
        .find(|parameter| parameter.name == name && !parameter.type_.trim().is_empty())
        .map(|parameter| parameter.type_.clone())
}

/// Condition of an `if`, subject of a `switch`, or the literal `try`.
pub(super) fn condition_text(statement: Node<'_>, source: &str) -> String {
    match statement.kind() {
        "if_statement" | "switch_statement" => {
            let field = if statement.kind() == "if_statement" {
                "condition"
            } else {
                "value"
            };
            statement
                .child_by_field_name(field)
                .map(|node| normalize_line(&node_text(&node, source)))
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "condition".to_owned())
        }
        "try_statement" => "try".to_owned(),
        _ => "condition".to_owned(),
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

/// Whether a call or object construction occurs below a node, excluding nested callables.
pub(super) fn has_call(node: Node<'_>) -> bool {
    if matches!(
        node.kind(),
        "invocation_expression" | "object_creation_expression"
    ) {
        return true;
    }
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .any(|child| !OPAQUE_KINDS.contains(&child.kind()) && has_call(child));
    found
}

/// Whether a variable declarator's initializer contains a call.
pub(super) fn initializer_has_call(statement: Node<'_>) -> bool {
    let mut cursor = statement.walk();
    let declaration = match statement
        .named_children(&mut cursor)
        .find(|child| child.kind() == "variable_declaration")
    {
        Some(node) => node,
        None => return false,
    };
    let mut declarators = declaration.walk();
    for declarator in declaration.named_children(&mut declarators) {
        if declarator.kind() != "variable_declarator" {
            continue;
        }
        let initializer = value_after_equals(declarator);
        if let Some(value) = initializer {
            if has_call(value) {
                return true;
            }
        }
    }
    false
}

/// All calls below a node as `(start byte, bare callee name)` pairs in source order.
pub(super) fn collect_calls(node: Node<'_>, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    visit_calls(node, source, &mut found);
    found.sort_by_key(|(byte, _)| *byte);
    found
}

/// Recursive half of [`collect_calls`]; nested callables belong to another body.
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if matches!(
        node.kind(),
        "invocation_expression" | "object_creation_expression"
    ) {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if OPAQUE_KINDS.contains(&child.kind()) {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare callee of a call: the last identifier of `A.B.C(...)`, or a constructed type.
pub(super) fn callee_bare_name(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "object_creation_expression" {
        return node
            .child_by_field_name("type")
            .map(|node| bare_name(&node_text(&node, source)))
            .filter(|name| !name.is_empty());
    }
    let target = node
        .child_by_field_name("function")
        .or_else(|| node.named_child(0))?;
    let mut identifiers = Vec::new();
    visit_identifiers(target, source, &mut identifiers);
    identifiers
        .pop()
        .map(|name| bare_name(&name))
        .filter(|name| !name.is_empty())
}

/// Collect identifier texts inside a subtree in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if node.kind() == "identifier" {
        out.push(node_text(&node, source));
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

/// Reduce a possibly qualified/generic type or member text to its bare last name.
pub(super) fn bare_name(text: &str) -> String {
    let mut name = text.trim();
    if let Some(index) = name.find('<') {
        name = &name[..index];
    }
    name.rsplit('.').next().unwrap_or(name).trim().to_owned()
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

/// Recursive half of [`collect_inputs`]; literals, callees and locals are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "string_literal"
        | "verbatim_string_literal"
        | "raw_string_literal"
        | "integer_literal"
        | "real_literal"
        | "boolean_literal"
        | "null_literal"
        | "character_literal"
        | "interpolated_string_expression" => return,
        "identifier" => {
            let text = node_text(&node, source);
            if !NON_INPUT_WORDS.contains(&text.as_str()) {
                out.push((node.start_byte(), text));
            }
            return;
        }
        "member_access_expression" | "qualified_name" => {
            let path = normalize_line(&node_text(&node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "invocation_expression" => {
            if let Some(arguments) = node.child_by_field_name("arguments") {
                visit_inputs(arguments, source, out);
            }
            return;
        }
        "object_creation_expression" => {
            if let Some(arguments) = node.child_by_field_name("arguments") {
                visit_inputs(arguments, source, out);
            }
            if let Some(initializer) = node.child_by_field_name("initializer") {
                visit_inputs(initializer, source, out);
            }
            return;
        }
        _ if OPAQUE_KINDS.contains(&node.kind()) => return,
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

/// Top two `//` or `///` lines directly above a statement, XML tags removed.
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
        let text = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//"))
            .map(strip_xml_tags)
            .unwrap_or_default();
        if text.is_empty() {
            break;
        }
        block.push(text);
    }
    block.reverse();
    (block.first().cloned(), block.get(1).cloned())
}

/// Remove `<tag>` sequences so XML doc comments read as plain sentences.
pub(super) fn strip_xml_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// One `throw` statement reduced to the facts needed by `ErrorSpec` and branches.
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
    if node.kind() == "throw_statement" {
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
        if OPAQUE_KINDS.contains(&child.kind()) {
            continue;
        }
        visit_throws(child, source, out);
    }
}

/// Code carried by `throw new X("CODE")` or `throw new FunctionError("CODE")`.
pub(super) fn throw_code(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(code) = first_string(node, source) {
        return Some(code);
    }
    let mut cursor = node.walk();
    let constructed = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "object_creation_expression");
    if let Some(constructed) = constructed {
        let name = constructed
            .child_by_field_name("type")
            .map(|node| bare_name(&node_text(&node, source)))
            .unwrap_or_default();
        if !name.is_empty() {
            return Some(name);
        }
    }
    let text = normalize_line(&node_text(&node, source));
    (!text.is_empty()).then_some(text)
}

/// First string literal inside a subtree, using source order for determinism.
pub(super) fn first_string(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "string_literal" | "verbatim_string_literal" | "raw_string_literal"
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
