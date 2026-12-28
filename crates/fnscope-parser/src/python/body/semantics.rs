use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;

/// Recursive half of [`collect_calls`]; nested functions belong to another body.
pub(super) fn visit_calls(node: Node<'_>, source: &str, out: &mut Vec<(usize, String)>) {
    if node.kind() == "call" {
        if let Some(callee) = callee_bare_name(node, source) {
            out.push((node.start_byte(), callee));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "function_definition" | "lambda" | "class_definition"
        ) {
            continue;
        }
        visit_calls(child, source, out);
    }
}

/// Bare callee of a Python call: the last identifier of `a.b.c(...)` is `c`.
pub(super) fn callee_bare_name(call: Node<'_>, source: &str) -> Option<String> {
    let target = call
        .child_by_field_name("function")
        .or_else(|| call.named_child(0))?;
    let mut identifiers = Vec::new();
    visit_identifiers(target, source, &mut identifiers);
    identifiers.pop()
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
        "comment" | "string" | "concatenated_string" | "type" => return,
        "assignment" | "augmented_assignment" => {
            if let Some(right) = node.child_by_field_name("right") {
                visit_inputs(right, source, out);
            }
            return;
        }
        "attribute" => {
            let path = normalize_line(&node_text(&node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
            }
            return;
        }
        "identifier" => {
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

/// Top two lines of the contiguous `#` block directly above a statement.
pub(super) fn preceding_hash_comments(
    source: &str,
    statement_row: usize,
) -> (Option<String>, Option<String>) {
    let lines: Vec<&str> = source.lines().collect();
    let mut block = Vec::new();
    let mut row = statement_row;
    while row > 0 {
        row -= 1;
        let line = lines.get(row).copied().unwrap_or("").trim();
        match line.strip_prefix('#') {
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

/// One `raise` statement reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct RaiseSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record `raise` sites in source order.
pub(super) fn collect_raise_sites(body: Node<'_>, source: &str) -> Vec<RaiseSite> {
    let mut sites = Vec::new();
    visit_raises(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_raise_sites`].
pub(super) fn visit_raises(node: Node<'_>, source: &str, out: &mut Vec<RaiseSite>) {
    if node.kind() == "raise_statement" {
        if let Some(code) = raise_code(node, source) {
            out.push(RaiseSite {
                byte: node.start_byte(),
                code,
                when: enclosing_condition(node, source),
            });
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_raises(child, source, out);
    }
}

/// Code carried by `raise ValueError("CODE")` or `raise AppError("CODE", ...)`.
pub(super) fn raise_code(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(code) = first_string(node, source) {
        return Some(code);
    }
    let mut cursor = node.walk();
    let first = node.named_children(&mut cursor).next()?;
    let name = if first.kind() == "call" {
        callee_bare_name(first, source)?
    } else {
        normalize_line(&node_text(&first, source))
    };
    (!name.is_empty()).then_some(name)
}

/// First string literal inside a subtree, using source order for determinism.
pub(super) fn first_string(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(node.kind(), "string" | "concatenated_string") {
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

/// Nearest enclosing `if` condition, or `explicit raise` for an unguarded site.
pub(super) fn enclosing_condition(raise: Node<'_>, source: &str) -> String {
    let mut current = raise.parent();
    while let Some(node) = current {
        if node.kind() == "if_statement" {
            if let Some(condition) = node.child_by_field_name("condition") {
                let text = normalize_line(&node_text(&condition, source));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        current = node.parent();
    }
    "explicit raise".to_owned()
}

/// Deduplicate raise sites by code, keeping the first occurrence and status.
pub(super) fn build_errors(sites: &[RaiseSite]) -> Vec<ErrorSpec> {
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

/// Derive Python purity, permissions, timeout and runtime from a function's source.
pub(super) fn classify_python_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let logging =
        lower.contains("print(") || lower.contains("logging") || lower.contains("logger.");
    let network = lower.contains("requests")
        || lower.contains("urllib")
        || lower.contains("socket")
        || lower.contains("http.client");
    let filesystem = lower.contains("open(")
        || lower.contains("pathlib")
        || lower.contains("os.")
        || lower.contains("shutil");
    let fs_write = lower.contains("write_text")
        || lower.contains("'w'")
        || lower.contains("\"w\"")
        || lower.contains("'a'")
        || lower.contains("\"a\"");
    let env_keys = extract_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if logging {
        permissions.insert("console:out".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    if filesystem {
        permissions.insert("fs:read".to_owned());
    }
    if fs_write {
        permissions.insert("fs:write".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{key}"));
    }

    let side_effect = logging || network || filesystem || !env_keys.is_empty();
    let purity = if side_effect {
        Purity::SideEffect
    } else {
        Purity::Pure
    };
    // Budgets and runtime labels match the existing adapters' contract values.
    let timeout_ms = if !side_effect {
        150
    } else if network {
        5000
    } else {
        1000
    };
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

/// Environment keys read via `os.environ[...]`, `os.getenv(...)` or `environ.get(...)`.
pub(super) fn extract_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let markers = [
        "os.environ[\"",
        "os.environ['",
        "environ[\"",
        "environ['",
        "getenv(\"",
        "getenv('",
        "environ.get(\"",
        "environ.get('",
    ];
    for marker in markers {
        let mut offset = 0usize;
        while let Some(index) = slice[offset..].find(marker) {
            let start = offset + index + marker.len();
            let rest = &slice[start..];
            match rest.find(|ch: char| ch == '"' || ch == '\'') {
                Some(end) => {
                    let key = &rest[..end];
                    if !key.is_empty() && !keys.contains(&key.to_owned()) {
                        keys.push(key.to_owned());
                    }
                    offset = start + end + 1;
                }
                None => break,
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// Source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: &Node<'_>, source: &str) -> String {
    node.utf8_text(source.as_bytes()).unwrap_or("").to_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove one layer of Python string quotes, including triple-quoted literals.
pub(super) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    for quote in ["\"\"\"", "'''"] {
        if trimmed.len() >= 6 && trimmed.starts_with(quote) && trimmed.ends_with(quote) {
            return trimmed[3..trimmed.len() - 3].trim().to_owned();
        }
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'\'' | b'"') && bytes[bytes.len() - 1] == bytes[0] {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}
