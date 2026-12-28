use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::Node;

use super::super::discover::{
    declarator_identity, find_function_declarator, node_text, normalize_line, parse_tree, unquote,
};
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Last identifier below a subtree, used for qualified call and stream targets.
pub(super) fn last_identifier(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "namespace_identifier" | "type_identifier"
    ) {
        let text = node_text(node, source.as_bytes());
        if !text.trim().is_empty() {
            return Some(text.trim().to_owned());
        }
    }
    if matches!(node.kind(), "comment" | "string_literal" | "char_literal") {
        return None;
    }
    let mut cursor = node.walk();
    let mut found = None;
    for child in node.named_children(&mut cursor) {
        if let Some(name) = last_identifier(child, source) {
            found = Some(name);
        }
    }
    found
}

/// Recognize `std::cout << ...` as a side-effecting call-like step.
pub(super) fn stream_callee(node: Node<'_>, source: &str) -> Option<String> {
    let operator = node.child_by_field_name("operator")?;
    if node_text(operator, source.as_bytes()).trim() != "<<" {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    let name = last_identifier(left, source)?;
    matches!(name.as_str(), "cout" | "cerr" | "clog").then_some(name)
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

/// Recursive half of [`collect_inputs`]; declarations contribute only their values.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "string_literal"
        | "char_literal"
        | "number_literal"
        | "primitive_type"
        | "placeholder_type_specifier"
        | "type_descriptor"
        | "type_qualifier"
        | "type_identifier"
        | "namespace_identifier"
        | "template_type"
        | "trailing_return_type"
        | "operator_name"
        | "destructor_name" => return,
        "qualified_identifier" => {
            let path = normalize_line(&node_text(node, source.as_bytes())).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "declaration" => {
            if let Some(value) = node.child_by_field_name("value") {
                visit_inputs(value, source, out);
            }
            let mut cursor = node.walk();
            for declarator in node.children_by_field_name("declarator", &mut cursor) {
                if let Some(value) = declarator.child_by_field_name("value") {
                    visit_inputs(value, source, out);
                }
            }
            return;
        }
        "identifier" | "field_identifier" => {
            let name = node_text(node, source.as_bytes());
            if !name.is_empty() && !NON_INPUT_WORDS.contains(&name.as_str()) {
                out.push((node.start_byte(), name));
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
// Conditions and declarations
// ---------------------------------------------------------------------------

/// The condition of a branch, or the switched value when no condition is named.
pub(super) fn branch_condition(statement: Node<'_>, source: &str) -> String {
    if let Some(condition) = statement.child_by_field_name("condition") {
        let value = condition.child_by_field_name("value").unwrap_or(condition);
        let text = normalize_line(&node_text(value, source.as_bytes()));
        if !text.is_empty() {
            return text;
        }
    }
    "condition".to_owned()
}

/// First assignment target and its declared or inferred display type.
pub(super) fn first_declaration(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Declaration> {
    match statement.kind() {
        "declaration" => {
            let mut cursor = statement.walk();
            let init = statement
                .children_by_field_name("declarator", &mut cursor)
                .find(|declarator| declarator.kind() == "init_declarator")?;
            let name = init
                .child_by_field_name("declarator")
                .and_then(|declarator| last_identifier(declarator, source))
                .unwrap_or_default();
            if name.is_empty() {
                return None;
            }
            let type_ = statement
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, source.as_bytes())))
                .or_else(|| {
                    init.child_by_field_name("value")
                        .map(|value| infer_cpp_type(&node_text(value, source.as_bytes()), found))
                });
            Some(Declaration { name, type_ })
        }
        "expression_statement" => {
            let call = find_first_call(statement)?;
            Some(Declaration {
                name: callee_name(call, source).unwrap_or_default(),
                type_: None,
            })
        }
        _ => None,
    }
}

/// Conservative display type inferred from a literal or a declared parameter.
pub(super) fn infer_cpp_type(text: &str, found: &DiscoveredFn) -> String {
    let text = text.trim();
    if text.starts_with('"') || text.starts_with('\'') {
        return "string".to_owned();
    }
    match text {
        "true" | "false" => return "bool".to_owned(),
        "NULL" | "nullptr" => return "pointer".to_owned(),
        _ => {}
    }
    if !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit()) {
        return "int".to_owned();
    }
    if text.parse::<f64>().is_ok() {
        return "float".to_owned();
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

/// One throw site reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct ErrorSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
    pub(super) status: Option<u16>,
}

/// Walk every descendant of the body and record throw sites in source order.
pub(super) fn collect_error_sites(body: Node<'_>, source: &str) -> Vec<ErrorSite> {
    let mut sites = Vec::new();
    visit_error_sites(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_error_sites`].
pub(super) fn visit_error_sites(node: Node<'_>, source: &str, out: &mut Vec<ErrorSite>) {
    if node.kind() == "throw_statement" {
        if let Some(site) = cpp_throw_site(node, source) {
            out.push(site);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_error_sites(child, source, out);
    }
}

/// First call expression below a node, used to read a thrown error's payload.
pub(super) fn find_first_call(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "call_expression" {
        return Some(node);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_first_call(child) {
            return Some(found);
        }
    }
    None
}

/// Code carried by `throw X("CODE")` or `throw std::runtime_error("CODE")`.
pub(super) fn cpp_throw_site(node: Node<'_>, source: &str) -> Option<ErrorSite> {
    let call = find_first_call(node)?;
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let first = arguments.named_children(&mut cursor).next()?;
    if first.kind() != "string_literal" {
        return None;
    }
    let code = unquote(&node_text(first, source.as_bytes()));
    if code.is_empty() {
        return None;
    }
    Some(ErrorSite {
        byte: node.start_byte(),
        code: code.clone(),
        when: enclosing_condition(node, source),
        status: status_for_code(&code),
    })
}

/// Nearest enclosing `if` condition, or a deterministic fallback.
pub(super) fn enclosing_condition(node: Node<'_>, source: &str) -> String {
    let mut current = node.parent();
    while let Some(parent) = current {
        if parent.kind() == "if_statement" {
            if let Some(clause) = parent.child_by_field_name("condition") {
                let value = clause.child_by_field_name("value").unwrap_or(clause);
                let text = normalize_line(&node_text(value, source.as_bytes()));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = parent.parent();
    }
    "explicit throw".to_owned()
}

/// Deduplicate throw sites by code, keeping the first occurrence and its status.
pub(super) fn build_errors(sites: &[ErrorSite]) -> Vec<ErrorSpec> {
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    for site in sites {
        if !seen.insert(site.code.clone()) {
            continue;
        }
        errors.push(ErrorSpec {
            code: site.code.clone(),
            status: site.status,
            when: site.when.clone(),
        });
    }
    errors
}

/// HTTP-like hint attached to a known error code.
pub(super) fn status_for_code(code: &str) -> Option<u16> {
    match code {
        "TOKEN_NOT_FOUND" | "VALIDATION_ERROR" | "INVALID_INPUT" => Some(422),
        "EMPTY_TEXT" | "EMPTY_SENTENCE" | "BAD_REQUEST" | "NEG" | "NEGATIVE_INPUT" => Some(400),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------

/// Derive C++ purity, permissions, timeout and runtime from a function's text.
pub(super) fn classify_cpp_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let console = lower.contains("std::cout")
        || lower.contains("std::cerr")
        || lower.contains("std::clog")
        || lower.contains("printf(")
        || lower.contains("cout <<")
        || lower.contains("cerr <<");
    let fs = lower.contains("fstream") || lower.contains("fopen");
    let fs_write = lower.contains("std::ofstream")
        || lower.contains("ios::out")
        || lower.contains("\"w\"")
        || lower.contains("\"a\"");
    let network = lower.contains("curl_") || lower.contains("socket(");
    let env_keys = extract_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if fs {
        permissions.insert("fs:read".to_owned());
        if fs_write {
            permissions.insert("fs:write".to_owned());
        }
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in env_keys {
        permissions.insert(format!("secrets:read:{key}"));
    }

    let side_effect = !permissions.is_empty();
    let purity = if side_effect {
        Purity::SideEffect
    } else {
        Purity::Pure
    };
    let timeout_ms = if !side_effect {
        150
    } else if network {
        5000
    } else {
        1000
    };
    // Reuse the contract's runtime labels so core and the UI need no C++ branch.
    let runtime = if side_effect {
        "node20".to_owned()
    } else {
        "universal".to_owned()
    };
    (
        purity,
        permissions.into_iter().collect(),
        timeout_ms,
        runtime,
    )
}
