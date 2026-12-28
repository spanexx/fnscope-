use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Derive Swift purity, permissions, timeout and runtime from a declaration's text.
pub(super) fn classify_swift_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let console =
        lower.contains("print(") || lower.contains("debugprint(") || lower.contains("os_log");
    let fs = lower.contains("filemanager") || lower.contains("data(contentsof:");
    let network = lower.contains("urlsession") || lower.contains("urlrequest");
    let env_keys = extract_environment_keys(slice);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if fs {
        permissions.insert("fs:read".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{}", key));
    }

    let side_effect = console || fs || network || !env_keys.is_empty();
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
    // Reuse the contract's runtime labels so core and the UI need no Swift branch.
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

/// Keys read through `ProcessInfo.processInfo.environment["KEY"]`.
pub(super) fn extract_environment_keys(slice: &str) -> Vec<String> {
    let lower = slice.to_ascii_lowercase();
    let marker = "processinfo.environment[";
    let mut keys = Vec::new();
    let mut offset = 0usize;
    while let Some(index) = lower[offset..].find(marker) {
        let start = offset + index + marker.len();
        let rest = &slice[start..];
        match rest.find('"') {
            Some(open) => {
                let after = &rest[open + 1..];
                match after.find('"') {
                    Some(close) => {
                        let key = &after[..close];
                        if !key.is_empty() && !keys.contains(&key.to_owned()) {
                            keys.push(key.to_owned());
                        }
                        offset = start + open + 1 + close + 1;
                    }
                    None => break,
                }
            }
            None => break,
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

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
