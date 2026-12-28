use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Contiguous `//` lines or one `/** ... */` block directly above a declaration.
pub(super) fn leading_doc_comment(source: &str, anchor_byte: usize) -> Option<String> {
    let before = &source[..anchor_byte];
    let anchor_line = before.bytes().filter(|byte| *byte == b'\n').count();
    if anchor_line == 0 {
        return None;
    }
    let lines: Vec<&str> = before.lines().collect();
    let mut row = anchor_line - 1;
    let trimmed = lines.get(row).copied().unwrap_or("").trim();
    let mut block: Vec<String> = Vec::new();
    if trimmed.ends_with("*/") {
        loop {
            let line = lines.get(row).copied().unwrap_or("").trim();
            block.push(strip_doc_line(line));
            if line.starts_with("/**") || row == 0 {
                break;
            }
            row -= 1;
        }
        block.reverse();
    } else {
        loop {
            let line = lines.get(row).copied().unwrap_or("").trim();
            match line.strip_prefix("//") {
                Some(comment) => block.push(comment.trim().to_owned()),
                None => break,
            }
            if row == 0 {
                break;
            }
            row -= 1;
        }
        block.reverse();
    }
    let text = block
        .into_iter()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

/// Remove one doc-comment line's delimiters and leading asterisk.
pub(super) fn strip_doc_line(line: &str) -> String {
    let mut text = line.trim();
    if let Some(rest) = text.strip_prefix("/**") {
        text = rest.trim();
    }
    if let Some(rest) = text.strip_suffix("*/") {
        text = rest.trim();
    }
    if let Some(rest) = text.strip_prefix('*') {
        text = rest.trim();
    }
    text.to_owned()
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: &Node<'_>, bytes: &[u8]) -> String {
    node.utf8_text(bytes).unwrap_or("").to_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
