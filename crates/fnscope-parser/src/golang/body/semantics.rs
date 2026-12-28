use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Collect identifier texts inside a subtree, in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "package_identifier"
    ) {
        out.push(node_text(node, source));
        return;
    }
    if node.kind() == "func_literal" || node.kind() == "comment" {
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

/// Recursive half of [`collect_inputs`]; declarations and type names are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment" | "type_identifier" | "package_identifier" | "qualified_type"
        | "pointer_type" | "slice_type" | "array_type" | "map_type" | "interface_type"
        | "struct_type" | "generic_type" | "function_type" | "channel_type" | "type_arguments"
        | "func_literal" => return,
        "selector_expression" => {
            let path = normalize_line(&node_text(node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "short_var_declaration" | "assignment_statement" => {
            if let Some(right) = node.child_by_field_name("right") {
                visit_inputs(right, source, out);
            }
            return;
        }
        "var_spec" => {
            if let Some(value) = node.child_by_field_name("value") {
                visit_inputs(value, source, out);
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

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

/// The condition of a branch, or the switched value when no condition is named.
pub(super) fn branch_condition(statement: Node<'_>, source: &str) -> String {
    let node = match statement
        .child_by_field_name("condition")
        .or_else(|| statement.child_by_field_name("value"))
    {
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
        "short_var_declaration" => {
            let name = statement
                .child_by_field_name("left")
                .and_then(|left| first_expression_text(left, source))?;
            let type_ = statement
                .child_by_field_name("right")
                .and_then(|right| first_expression_text(right, source))
                .map(|text| infer_go_type(&text, found));
            Some(Declaration { name, type_ })
        }
        "var_declaration" => {
            let mut cursor = statement.walk();
            let spec = statement
                .named_children(&mut cursor)
                .find(|child| child.kind() == "var_spec")?;
            let name = spec
                .child_by_field_name("name")
                .map(|name| normalize_line(&node_text(name, source)))
                .filter(|name| !name.is_empty())?;
            let annotated = spec
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, source)))
                .filter(|text| !text.is_empty());
            let inferred = spec
                .child_by_field_name("value")
                .and_then(|value| first_expression_text(value, source))
                .map(|text| infer_go_type(&text, found));
            Some(Declaration {
                name,
                type_: annotated.or(inferred),
            })
        }
        "assignment_statement" => {
            let name = statement
                .child_by_field_name("left")
                .and_then(|left| first_expression_text(left, source))?;
            Some(Declaration { name, type_: None })
        }
        _ => None,
    }
}

/// Text of the first expression in an `expression_list`, normalized to one line.
pub(super) fn first_expression_text(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let first = node.named_children(&mut cursor).next()?;
    let text = normalize_line(&node_text(first, source));
    (!text.is_empty()).then_some(text)
}

/// Conservative display type inferred from a literal or a declared parameter.
pub(super) fn infer_go_type(text: &str, found: &DiscoveredFn) -> String {
    if text.starts_with('"') || text.starts_with('`') {
        return "string".to_owned();
    }
    match text {
        "true" | "false" => return "bool".to_owned(),
        "nil" => return "nil".to_owned(),
        _ => {}
    }
    if !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit()) {
        return "int".to_owned();
    }
    if text.parse::<f64>().is_ok() {
        return "float64".to_owned();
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

/// Which Go construct produced an error fact, used for the `when` fallback.
#[derive(Clone, Copy)]
pub(super) enum ErrorKind {
    Panic,
    Constructor,
    Propagated,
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
        "call_expression" => go_error_call(node, source),
        "return_statement" => {
            go_error_return(node, source).map(|code| (code, ErrorKind::Propagated))
        }
        _ => None,
    };
    if let Some((code, kind)) = found {
        out.push(ErrorSite {
            byte: node.start_byte(),
            code,
            when: enclosing_condition(node, source, kind),
        });
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_error_sites(child, source, out);
    }
}

/// Code carried by `panic("CODE")`, `errors.New("CODE")` or `fmt.Errorf("CODE")`.
pub(super) fn go_error_call(node: Node<'_>, source: &str) -> Option<(String, ErrorKind)> {
    let function = node.child_by_field_name("function")?;
    let target = normalize_line(&node_text(function, source)).replace(' ', "");
    let kind = match target.as_str() {
        "panic" => ErrorKind::Panic,
        "errors.New" | "fmt.Errorf" => ErrorKind::Constructor,
        _ => return None,
    };
    let arguments = node.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let first = arguments.named_children(&mut cursor).next()?;
    if !matches!(
        first.kind(),
        "interpreted_string_literal" | "raw_string_literal"
    ) {
        return None;
    }
    let code = unquote(&node_text(first, source));
    if code.is_empty() {
        return None;
    }
    Some((code, kind))
}

/// Recognize the Go idiom `return value, err` (or `return err`) as an error site.
pub(super) fn go_error_return(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if is_err_expression(child, source) {
            return Some("ERR".to_owned());
        }
    }
    None
}

/// True when an expression is the bare `err` identifier, including the last
/// element of a multi-value Go return list.
pub(super) fn is_err_expression(node: Node<'_>, source: &str) -> bool {
    match node.kind() {
        "identifier" => node_text(node, source).trim() == "err",
        "expression_list" => {
            let mut cursor = node.walk();
            let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
            children
                .last()
                .map(|last| is_err_expression(*last, source))
                .unwrap_or(false)
        }
        _ => false,
    }
}

/// Nearest enclosing `if` condition, or a kind-specific deterministic fallback.
pub(super) fn enclosing_condition(node: Node<'_>, source: &str, kind: ErrorKind) -> String {
    let mut current = node.parent();
    while let Some(parent) = current {
        if parent.kind() == "if_statement" {
            if let Some(condition) = parent.child_by_field_name("condition") {
                let text = normalize_line(&node_text(condition, source));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = parent.parent();
    }
    match kind {
        ErrorKind::Panic => "explicit panic".to_owned(),
        ErrorKind::Constructor => "explicit error".to_owned(),
        ErrorKind::Propagated => "propagated error".to_owned(),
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
