use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Add one type's named fields to the index when it declares any.
pub(super) fn index_one_type(
    node: Node<'_>,
    source: &str,
    map: &mut BTreeMap<String, ReturnShape>,
) {
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, source.as_bytes()).trim().to_owned())
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let mut fields = Vec::new();
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            match member.kind() {
                "field_declaration" => collect_field_declaration(member, source, &mut fields),
                "property_declaration" => collect_property_declaration(member, source, &mut fields),
                _ => {}
            }
        }
    }
    if let Some(primary) = primary_constructor(node) {
        for parameter in extract_parameters(primary, source.as_bytes()) {
            fields.push(ReturnField {
                name: parameter.name,
                type_: parameter.type_,
            });
        }
    }
    if !fields.is_empty() {
        map.insert(
            name.clone(),
            ReturnShape {
                type_: name,
                fields,
            },
        );
    }
}

/// Append one field per `variable_declarator` of a `field_declaration`.
pub(super) fn collect_field_declaration(
    node: Node<'_>,
    source: &str,
    fields: &mut Vec<ReturnField>,
) {
    let bytes = source.as_bytes();
    let mut cursor = node.walk();
    let declaration = match node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "variable_declaration")
    {
        Some(node) => node,
        None => return,
    };
    let type_ = declaration
        .child_by_field_name("type")
        .map(|node| node_text(&node, bytes).trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let mut declarators = declaration.walk();
    for declarator in declaration.named_children(&mut declarators) {
        if declarator.kind() != "variable_declarator" {
            continue;
        }
        if let Some(name) = declarator.child_by_field_name("name") {
            let name = node_text(&name, bytes).trim().to_owned();
            if !name.is_empty() {
                fields.push(ReturnField {
                    name,
                    type_: type_.clone(),
                });
            }
        }
    }
}

/// Append one field for a `property_declaration` with a name and a type.
pub(super) fn collect_property_declaration(
    node: Node<'_>,
    source: &str,
    fields: &mut Vec<ReturnField>,
) {
    let bytes = source.as_bytes();
    let name = match node.child_by_field_name("name") {
        Some(node) => node_text(&node, bytes).trim().to_owned(),
        None => return,
    };
    let type_ = match node.child_by_field_name("type") {
        Some(node) => node_text(&node, bytes).trim().to_owned(),
        None => return,
    };
    if !name.is_empty() && !type_.is_empty() {
        fields.push(ReturnField { name, type_ });
    }
}

/// True when the declaration carries an `async` modifier child.
pub(super) fn is_async(node: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "modifier" && node_text(&child, bytes).trim() == "async");
    found
}

/// Named value after an `=` token in a parameter or variable declarator.
///
/// `expression` is a hidden supertype, so the initializer is a concrete
/// literal/call node; matching a child of kind `expression` never finds it.
pub(crate) fn value_after_equals<'tree>(node: Node<'tree>) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    let children: Vec<Node<'tree>> = node.children(&mut cursor).collect();
    for pair in children.windows(2) {
        if pair[0].kind() == "=" && pair[1].is_named() {
            return Some(pair[1]);
        }
    }
    None
}

/// True when a parameter's own type carries the `?` nullable marker.
pub(super) fn is_nullable_parameter(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    if node.children(&mut cursor).any(|child| child.kind() == "?") {
        return true;
    }
    match node.child_by_field_name("type") {
        Some(type_node) => {
            let mut type_cursor = type_node.walk();
            let found = type_node
                .children(&mut type_cursor)
                .any(|child| child.kind() == "?");
            found
        }
        None => false,
    }
}

/// Leading doc comment of a callable, inheriting its type's doc block when absent.
pub(super) fn doc_description(source: &str, node: Node<'_>) -> Option<String> {
    if let Some(text) = leading_slash_comments(source, node.start_byte()) {
        return Some(text);
    }
    let mut current = node.parent();
    while let Some(parent) = current {
        if TYPE_KINDS.contains(&parent.kind()) {
            return leading_slash_comments(source, parent.start_byte());
        }
        current = parent.parent();
    }
    None
}

/// Contiguous `//` or `///` lines directly above a declaration, XML tags removed.
pub(super) fn leading_slash_comments(source: &str, anchor_byte: usize) -> Option<String> {
    let before = &source[..anchor_byte];
    let anchor_line = before.bytes().filter(|byte| *byte == b'\n').count();
    if anchor_line == 0 {
        return None;
    }
    let lines: Vec<&str> = before.lines().collect();
    let mut block = Vec::new();
    let mut row = anchor_line - 1;
    loop {
        let line = lines.get(row).copied().unwrap_or("").trim();
        let text = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//"))
            .map(strip_xml_tags)
            .unwrap_or_default();
        if text.is_empty() {
            break;
        }
        block.push(text);
        if row == 0 {
            break;
        }
        row -= 1;
    }
    if block.is_empty() {
        return None;
    }
    block.reverse();
    Some(block.join(" "))
}

/// Remove `<tag>` sequences so XML doc comments read as plain sentences.
pub(super) fn strip_xml_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: &Node<'_>, bytes: &[u8]) -> String {
    node.utf8_text(bytes).unwrap_or("").to_owned()
}
