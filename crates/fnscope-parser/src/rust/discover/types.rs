use fnscope_model::{Parameter, ReturnField, ReturnShape};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Parse JSDoc/line-comment text into a description, `@param` texts and `@tags` values.
pub(super) fn parse_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut line = line.trim();
        for prefix in ["/**", "///", "//!", "/*", "*/", "//", "*"] {
            if let Some(rest) = line.strip_prefix(prefix) {
                line = rest.trim();
            }
        }
        line = line.trim_end_matches("*/").trim();
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }

    let mut doc = DocInfo::default();
    let mut description_lines = Vec::new();
    for line in lines {
        if let Some(rest) = line.strip_prefix("@param") {
            let mut words = rest.split_whitespace();
            let mut name = words.next().unwrap_or_default().to_string();
            if name.starts_with('{') {
                name = words.next().unwrap_or_default().to_string();
            }
            let description = words.collect::<Vec<_>>().join(" ");
            if !name.is_empty() {
                doc.param_descriptions.insert(name, description);
            }
        } else if let Some(rest) = line.strip_prefix("@tags") {
            for tag in rest.split(',') {
                let tag = tag.trim();
                if !tag.is_empty() {
                    doc.tags.push(tag.to_string());
                }
            }
        } else if !line.starts_with('@') {
            description_lines.push(line);
        }
    }
    if !description_lines.is_empty() {
        doc.description = Some(description_lines.join(" "));
    }
    doc
}

/// Combine the contiguous `///` doc lines immediately above a Rust declaration.
pub(super) fn leading_rust_doc(
    root: Node,
    declaration_start: usize,
    bytes: &[u8],
) -> Option<String> {
    let mut comments = Vec::new();
    collect_rust_doc_comments(root, declaration_start, bytes, &mut comments);
    comments.sort_by_key(|node| node.start_byte());

    let mut chosen = Vec::new();
    let mut cursor_end = declaration_start;
    for comment in comments.into_iter().rev() {
        if comment.end_byte() > cursor_end {
            continue;
        }
        if bytes[comment.end_byte()..cursor_end]
            .iter()
            .any(|byte| !byte.is_ascii_whitespace())
        {
            break;
        }
        cursor_end = comment.start_byte();
        chosen.push(comment);
    }
    if chosen.is_empty() {
        return None;
    }
    chosen.reverse();
    let mut raw = String::new();
    for comment in chosen {
        raw.push_str(&node_text(&comment, bytes));
        raw.push('\n');
    }
    Some(raw)
}

/// Recursive half of [`leading_rust_doc`]; only doc comments qualify.
pub(super) fn collect_rust_doc_comments<'a>(
    node: Node<'a>,
    limit: usize,
    bytes: &[u8],
    out: &mut Vec<Node<'a>>,
) {
    if matches!(node.kind(), "line_comment" | "block_comment")
        && node.end_byte() <= limit
        && (node_text(&node, bytes).trim_start().starts_with("///")
            || node.child_by_field_name("doc").is_some())
    {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rust_doc_comments(child, limit, bytes, out);
    }
}

/// Find the closest comment that ends immediately before `declaration_start`.
pub(super) fn leading_comment(
    root: Node,
    declaration_start: usize,
    bytes: &[u8],
) -> Option<String> {
    let mut best: Option<Node> = None;
    collect_comments(root, declaration_start, &mut best);
    let comment = best?;
    let between = &bytes[comment.end_byte()..declaration_start];
    if between.iter().any(|b| !b.is_ascii_whitespace()) {
        return None;
    }
    Some(node_text(&comment, bytes))
}

pub(super) fn collect_comments<'a>(node: Node<'a>, limit: usize, best: &mut Option<Node<'a>>) {
    if matches!(node.kind(), "comment" | "line_comment" | "block_comment")
        && node.end_byte() <= limit
        && best
            .as_ref()
            .map_or(true, |current| node.end_byte() > current.end_byte())
    {
        *best = Some(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, limit, best);
    }
}

/// Walk up through wrappers so a documented declaration uses its statement's start byte.
pub(super) fn statement_start(node: Node) -> usize {
    let mut current = node;
    while let Some(parent) = current.parent() {
        match parent.kind() {
            "export_statement"
            | "lexical_declaration"
            | "variable_declaration"
            | "variable_declarator"
            | "public_field_definition" => current = parent,
            _ => break,
        }
    }
    current.start_byte()
}

pub(super) fn root_of(mut node: Node) -> Node {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}

/// True when `async` appears in the function header rather than in its body.
pub(super) fn is_async(node: Node, bytes: &[u8]) -> bool {
    let body = node.child_by_field_name("body").map(|body| body.id());
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(|child| {
        Some(child.id()) != body
            && (child.kind() == "async" || node_text(&child, bytes).trim() == "async")
    });
    found
}

/// Exact source text of a node, tolerating a slice that is not valid UTF-8.
pub(super) fn node_text(node: &Node, bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned()
}

/// Remove a leading colon and surrounding whitespace from a type-annotation slice.
pub(super) fn strip_colon(text: &str) -> String {
    text.trim().trim_start_matches(':').trim().to_string()
}
