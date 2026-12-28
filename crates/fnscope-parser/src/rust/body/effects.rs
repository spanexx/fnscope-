use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Recursive half of [`rust_err_code`]; finds the first `Err(...)` call in source order.
pub(super) fn visit_err_calls<'tree>(
    node: Node<'tree>,
    source: &str,
    out: &mut Option<Node<'tree>>,
) {
    if out.is_some() {
        return;
    }
    if node.kind() == "call_expression" && callee_bare_name(node, source).as_deref() == Some("Err")
    {
        *out = Some(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_err_calls(child, source, out);
        if out.is_some() {
            return;
        }
    }
}

/// Last segment of a Rust variant path such as `AppError::NotFound`.
pub(super) fn rust_variant_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" | "type_identifier" => {
            let text = node_text(node, source);
            (!text.is_empty()).then_some(text)
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            let text = node_text(node, source);
            let last = text.rsplit("::").next().unwrap_or("").trim().to_string();
            (!last.is_empty()).then_some(last)
        }
        "call_expression" => node
            .child_by_field_name("function")
            .and_then(|function| rust_variant_name(function, source)),
        _ => None,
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

/// HTTP-like hint attached to a known error code.
pub(super) fn status_for_code(code: &str) -> Option<u16> {
    match code {
        "TOKEN_NOT_FOUND" | "VALIDATION_ERROR" | "INVALID_INPUT" => Some(422),
        "EMPTY_SENTENCE" | "INSECURE_PROTOCOL" | "BAD_REQUEST" => Some(400),
        "NOT_FOUND" => Some(404),
        "UNAUTHORIZED" => Some(401),
        "FORBIDDEN" => Some(403),
        _ => Some(500),
    }
}

// ---------------------------------------------------------------------------
// Purity, permissions and budgets
// ---------------------------------------------------------------------------

/// Derives Rust purity, permissions, timeout and runtime from a function's source text.
pub(super) fn classify_rust_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let logging = lower.contains("println!") || lower.contains("eprintln!");
    let network = lower.contains("reqwest")
        || lower.contains("std::net")
        || lower.contains("tcpstream")
        || lower.contains("tcplistener")
        || lower.contains("udpsocket");
    let fs_read = lower.contains("std::fs::read")
        || lower.contains("fs::read")
        || lower.contains("file::open")
        || lower.contains("read_to_string");
    let fs_write = lower.contains("std::fs::write")
        || lower.contains("fs::write")
        || lower.contains("std::fs::create")
        || lower.contains("std::fs::remove")
        || lower.contains("file::create");
    let env_keys = extract_rust_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if logging {
        permissions.insert("console:out".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    if fs_read {
        permissions.insert("fs:read".to_owned());
    }
    if fs_write {
        permissions.insert("fs:write".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{}", key));
    }

    let side_effect = logging || network || fs_read || fs_write || !env_keys.is_empty();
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

/// Environment variable names read through `std::env::var("KEY")`.
pub(super) fn extract_rust_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for marker in ["env::var(\"", "env::var_os(\""] {
        let mut offset = 0usize;
        while let Some(index) = slice[offset..].find(marker) {
            let start = offset + index + marker.len();
            match slice[start..].find('"') {
                Some(end) => {
                    let key = slice[start..start + end].to_owned();
                    if !key.is_empty() && !keys.contains(&key) {
                        keys.push(key);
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
pub(super) fn node_text(node: Node<'_>, source: &str) -> String {
    node.utf8_text(source.as_bytes()).unwrap_or("").to_owned()
}

/// Collapses every whitespace run into a single space and trims the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
