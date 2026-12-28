use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::effects::*;

/// Collect identifier texts inside a subtree, in source order.
pub(super) fn visit_identifiers(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if matches!(node.kind(), "identifier" | "field_identifier") {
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

/// Recursive half of [`collect_inputs`]; types and declaration targets are skipped.
pub(super) fn visit_inputs(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    match node.kind() {
        "comment"
        | "type_identifier"
        | "primitive_type"
        | "sized_type_specifier"
        | "type_qualifier"
        | "storage_class_specifier"
        | "struct_specifier"
        | "union_specifier"
        | "enum_specifier"
        | "parameter_list" => return,
        "declaration" => {
            let mut cursor = node.walk();
            for declarator in node.children_by_field_name("declarator", &mut cursor) {
                visit_inputs(declarator, source, out);
            }
            return;
        }
        "init_declarator" => {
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

/// The condition of a branch, or `condition` when no condition is named.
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

/// One assignment target and its declared or inferred display type.
pub(super) struct Declaration {
    pub(super) name: String,
    pub(super) type_: Option<String>,
}

/// First assignment target of a statement, if any.
pub(super) fn first_declaration(
    statement: Node<'_>,
    source: &str,
    found: &DiscoveredFn,
) -> Option<Declaration> {
    match statement.kind() {
        "declaration" => {
            let mut cursor = statement.walk();
            let declarator = statement
                .children_by_field_name("declarator", &mut cursor)
                .next()?;
            let name = bare_identifier(declarator, source);
            if name.is_empty() {
                return None;
            }
            let prefix = if declarator.start_byte() > statement.start_byte() {
                normalize_line(&String::from_utf8_lossy(
                    &source.as_bytes()[statement.start_byte()..declarator.start_byte()],
                ))
            } else {
                String::new()
            };
            let type_ = if prefix.is_empty() {
                None
            } else {
                Some(prefix)
            };
            Some(Declaration { name, type_ })
        }
        "expression_statement" => {
            let assignment = statement.named_child(0)?;
            if assignment.kind() != "assignment_expression" {
                return None;
            }
            let name = assignment
                .child_by_field_name("left")
                .map(|left| normalize_line(&node_text(left, source)))
                .unwrap_or_default();
            if name.is_empty() {
                return None;
            }
            let type_ = assignment
                .child_by_field_name("right")
                .map(|right| infer_c_type(&normalize_line(&node_text(right, source)), found));
            Some(Declaration { name, type_ })
        }
        _ => None,
    }
}

/// Conservative display type inferred from a literal or a declared parameter.
pub(super) fn infer_c_type(text: &str, found: &DiscoveredFn) -> String {
    if text.starts_with('"') {
        return "char *".to_owned();
    }
    match text {
        "NULL" => return "pointer".to_owned(),
        "true" | "false" => return "int".to_owned(),
        _ => {}
    }
    if text.parse::<f64>().is_ok() {
        return if text.contains('.') {
            "double".to_owned()
        } else {
            "int".to_owned()
        };
    }
    found
        .parameters
        .iter()
        .find(|parameter| parameter.name == text && !parameter.type_.trim().is_empty())
        .map(|parameter| parameter.type_.clone())
        .unwrap_or_else(|| "unknown".to_owned())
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

/// Which C construct produced an error fact, used for the `when` fallback.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ErrorKind {
    Fprintf,
    GuardReturn,
    Assert,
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
        "call_expression" => c_error_call(node, source),
        "return_statement" => {
            c_error_return(node, source).map(|code| (code, ErrorKind::GuardReturn))
        }
        _ => None,
    };
    if let Some((code, kind)) = found {
        let enclosing = enclosing_condition(node, source);
        // A bare `return -1` / `return NULL` only counts as an error inside a
        // guard; a normal error return is just a Return step.
        if kind != ErrorKind::GuardReturn || enclosing.is_some() {
            out.push(ErrorSite {
                byte: node.start_byte(),
                code,
                when: enclosing.unwrap_or_else(|| fallback_when(kind)),
            });
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_error_sites(child, source, out);
    }
}

/// Code carried by `fprintf(stderr, "CODE")` or `assert(expr)`.
pub(super) fn c_error_call(node: Node<'_>, source: &str) -> Option<(String, ErrorKind)> {
    let function = node.child_by_field_name("function")?;
    let target = normalize_line(&node_text(function, source)).replace(' ', "");
    let arguments = node.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let args: Vec<Node<'_>> = arguments.named_children(&mut cursor).collect();
    match target.as_str() {
        "fprintf" => {
            let first = args.first()?;
            if !node_text(*first, source).contains("stderr") {
                return None;
            }
            let literal = args.iter().find(|arg| arg.kind() == "string_literal")?;
            let code = unquote(&node_text(*literal, source));
            (!code.is_empty()).then_some((code, ErrorKind::Fprintf))
        }
        "assert" => {
            if args.is_empty() {
                return None;
            }
            Some(("ASSERT".to_owned(), ErrorKind::Assert))
        }
        _ => None,
    }
}

/// Recognize `return -1` and `return NULL` as guard error returns.
pub(super) fn c_error_return(node: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(node, source);
    let text = text.trim().trim_end_matches(';').trim();
    match text {
        "return -1" => Some("ERR".to_owned()),
        "return NULL" => Some("NULL".to_owned()),
        _ => None,
    }
}

/// Nearest enclosing `if` condition, or `None` when the site is unguarded.
pub(super) fn enclosing_condition(node: Node<'_>, source: &str) -> Option<String> {
    let mut current = node.parent();
    while let Some(parent) = current {
        if parent.kind() == "if_statement" {
            if let Some(condition) = parent.child_by_field_name("condition") {
                let text = normalize_line(&node_text(condition, source));
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        current = parent.parent();
    }
    None
}

/// Deterministic fallback when no enclosing `if` names the trigger.
pub(super) fn fallback_when(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::Fprintf => "explicit stderr report".to_owned(),
        ErrorKind::GuardReturn => "error return".to_owned(),
        ErrorKind::Assert => "assertion failed".to_owned(),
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
        "EMPTY_TEXT" | "EMPTY_SENTENCE" | "INSECURE_PROTOCOL" | "BAD_REQUEST" | "ERR" | "NULL"
        | "ASSERT" => Some(400),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------

/// Derive C purity, permissions, timeout and runtime from a function node.
pub(super) fn classify_c_effects(
    node: Node<'_>,
    source: &str,
) -> (Purity, Vec<String>, u64, String) {
    let callees = collect_all_callees(node, source);
    let console = callees
        .iter()
        .any(|name| matches!(name.as_str(), "printf" | "puts" | "fprintf"));
    let read_fs = callees
        .iter()
        .any(|name| matches!(name.as_str(), "fopen" | "fread"));
    let write_fs = callees
        .iter()
        .any(|name| matches!(name.as_str(), "fwrite" | "remove"));
    let network = callees
        .iter()
        .any(|name| matches!(name.as_str(), "socket" | "connect") || name.starts_with("curl_"));
    let env_keys = extract_env_keys(node, source);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if read_fs {
        permissions.insert("fs:read".to_owned());
    }
    if write_fs {
        permissions.insert("fs:write".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in &env_keys {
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
    // Reuse the contract's runtime labels so core and the UI need no C branch.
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
