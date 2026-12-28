use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use super::super::{callee_name, node_text, normalize_line, unquote};
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;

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
        "comment" | "string" | "simple_symbol" | "delimited_symbol" | "integer" | "float"
        | "complex" | "rational" | "regex" | "character" | "true" | "false" | "nil" => return,
        "assignment" | "operator_assignment" => {
            if let Some(right) = node.child_by_field_name("right") {
                visit_inputs(right, source, out);
            }
            return;
        }
        "identifier" | "instance_variable" | "class_variable" | "global_variable" | "constant" => {
            let text = node_text(&node, source);
            if !NON_INPUT_WORDS.contains(&text.as_str()) {
                out.push((node.start_byte(), text));
            }
            return;
        }
        "scope_resolution" => {
            let path = normalize_line(&node_text(&node, source)).replace(' ', "");
            if !path.is_empty() {
                out.push((node.start_byte(), path));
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

/// One Ruby `raise` call reduced to the facts needed by `ErrorSpec` and branches.
pub(super) struct RaiseSite {
    pub(super) byte: usize,
    pub(super) code: String,
    pub(super) when: String,
}

/// Walk every descendant of the body and record `raise`/`fail` sites in source order.
pub(super) fn collect_raise_sites(body: Node<'_>, source: &str) -> Vec<RaiseSite> {
    let mut sites = Vec::new();
    visit_raises(body, source, &mut sites);
    sites.sort_by_key(|site| site.byte);
    sites
}

/// Recursive half of [`collect_raise_sites`].
pub(super) fn visit_raises(node: Node<'_>, source: &str, out: &mut Vec<RaiseSite>) {
    if node.kind() == "call" {
        let is_raise =
            callee_name(node, source).is_some_and(|name| matches!(name.as_str(), "raise" | "fail"));
        if is_raise {
            if let Some(code) = raise_code(node, source) {
                out.push(RaiseSite {
                    byte: node.start_byte(),
                    code,
                    when: enclosing_condition(node, source),
                });
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_raises(child, source, out);
    }
}

/// Code carried by `raise Error, "CODE"` or `raise Error.new("CODE")`.
pub(super) fn raise_code(node: Node<'_>, source: &str) -> Option<String> {
    first_string(node, source)
}

/// First string literal inside a subtree, using source order for determinism.
pub(super) fn first_string(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "string" {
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

/// Nearest enclosing branch condition, or `explicit raise` for an unguarded site.
pub(super) fn enclosing_condition(raise: Node<'_>, source: &str) -> String {
    let mut current = raise.parent();
    while let Some(node) = current {
        let field = match node.kind() {
            "if" | "unless" | "elsif" | "while" | "until" | "if_modifier" | "unless_modifier" => {
                "condition"
            }
            "case" | "case_match" => "value",
            "when" | "in_clause" => "pattern",
            "rescue" => return "rescue".to_owned(),
            _ => {
                current = node.parent();
                continue;
            }
        };
        if let Some(condition) = node.child_by_field_name(field) {
            let text = normalize_line(&node_text(&condition, source));
            if !text.is_empty() {
                return text;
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

/// Derive Ruby purity, permissions, timeout and runtime from a function's source.
pub(super) fn classify_ruby_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let console = [
        "puts", "print", "p", "pp", "warn", "STDOUT", "$stdout", "STDERR", "$stderr",
    ]
    .iter()
    .any(|word| contains_word(slice, word));
    let filesystem = slice.contains("File.")
        || slice.contains("IO.")
        || slice.contains("Dir.")
        || slice.contains("FileUtils.");
    let fs_write = slice.contains("File.write")
        || slice.contains("File.open")
        || slice.contains("Dir.mkdir")
        || slice.contains("FileUtils.")
        || slice.contains("delete")
        || slice.contains("unlink")
        || slice.contains("'w'")
        || slice.contains("\"w\"")
        || slice.contains("'a'")
        || slice.contains("\"a\"");
    let network =
        slice.contains("Net::HTTP") || slice.contains("URI.open") || slice.contains("Socket");
    let env_keys = extract_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if filesystem {
        permissions.insert("fs:read".to_owned());
    }
    if fs_write {
        permissions.insert("fs:write".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{key}"));
    }

    let side_effect = console || filesystem || network || !env_keys.is_empty();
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

/// Whether `word` occurs as a standalone identifier-like token in `slice`.
pub(super) fn contains_word(slice: &str, word: &str) -> bool {
    let bytes = slice.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() {
        return false;
    }
    let mut offset = 0usize;
    while let Some(index) = slice[offset..].find(word) {
        let start = offset + index;
        let before_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
        let after = start + needle.len();
        let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        offset = start + needle.len();
    }
    false
}

/// Bytes that glue a marker into a larger Ruby identifier.
pub(super) fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'@' | b'$' | b'?' | b'!')
}

/// Environment keys read via `ENV["KEY"]` or `ENV.fetch("KEY")`.
pub(super) fn extract_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for marker in ["ENV[\"", "ENV['", "ENV.fetch(\"", "ENV.fetch('"] {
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
