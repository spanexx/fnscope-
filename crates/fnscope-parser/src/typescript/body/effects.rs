use std::collections::BTreeSet;

use fnscope_model::{step_code_hash, ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Language, Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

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

/// Derives purity, permissions, timeout and runtime from a function's source text.
pub(super) fn classify_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let network = lower.contains("fetch(")
        || lower.contains("axios.")
        || lower.contains("http.")
        || lower.contains("https.request")
        || lower.contains("node:http");
    let fs_read = lower.contains("node:fs") || lower.contains("fs.") || lower.contains("readfile");
    let fs_write =
        lower.contains("writefile") || lower.contains("appendfile") || lower.contains("fs.write");
    let database = lower.contains("database") || lower.contains("query(");
    let logging = lower.contains("console.log");
    let env_keys = extract_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    if fs_read {
        permissions.insert("fs:read".to_owned());
    }
    if fs_write {
        permissions.insert("fs:write".to_owned());
    }
    if database {
        permissions.insert("db:query".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{}", key));
    }

    let side_effect = network || fs_read || fs_write || database || logging || !env_keys.is_empty();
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

/// Environment variable names read through `process.env.<KEY>`.
pub(super) fn extract_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let bytes = slice.as_bytes();
    let marker = b"process.env.";
    let mut index = 0;
    while index + marker.len() <= bytes.len() {
        if &bytes[index..index + marker.len()] == marker {
            let start = index + marker.len();
            let mut end = start;
            if end < bytes.len() && (bytes[end].is_ascii_alphabetic() || bytes[end] == b'_') {
                end += 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                let key = slice[start..end].to_owned();
                if !keys.contains(&key) {
                    keys.push(key);
                }
                index = end;
                continue;
            }
        }
        index += 1;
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
