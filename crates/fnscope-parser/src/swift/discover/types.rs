use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

impl TypeIndex {
    /// Walk the whole tree once so a type declared after its use is resolvable.
    pub(super) fn build(root: Node, bytes: &[u8]) -> Self {
        let mut index = Self {
            named: HashMap::new(),
            aliases: HashMap::new(),
        };
        index.walk(root, bytes);
        index
    }

    /// Recursive half of [`TypeIndex::build`].
    pub(super) fn walk(&mut self, node: Node, bytes: &[u8]) {
        match node.kind() {
            "class_declaration" => {
                let kind = node
                    .child_by_field_name("declaration_kind")
                    .map(|n| node_text(&n, bytes))
                    .unwrap_or_default();
                if matches!(kind.as_str(), "class" | "struct" | "actor") {
                    if let (Some(name), Some(body)) = (
                        node.child_by_field_name("name"),
                        node.child_by_field_name("body"),
                    ) {
                        let fields = stored_properties(body, bytes);
                        self.named.insert(node_text(&name, bytes), fields);
                    }
                }
            }
            "typealias_declaration" => {
                if let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ) {
                    self.aliases
                        .insert(node_text(&name, bytes), node_text(&value, bytes));
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    /// Named types first, then aliases whose fields copy their target's fields.
    pub(super) fn named_map(&self) -> BTreeMap<String, ReturnShape> {
        let mut map = BTreeMap::new();
        for (name, fields) in &self.named {
            if !fields.is_empty() {
                map.insert(
                    name.clone(),
                    ReturnShape {
                        type_: name.clone(),
                        fields: fields.clone(),
                    },
                );
            }
        }
        for (alias, target) in &self.aliases {
            let fields = resolve_fields_from_map(target, &map);
            if !fields.is_empty() {
                map.insert(
                    alias.clone(),
                    ReturnShape {
                        type_: alias.clone(),
                        fields,
                    },
                );
            }
        }
        map
    }

    /// The type index for discovery equals the named map: Swift has no inline
    /// object literal that could contribute anonymous shapes.
    pub(super) fn full_map(&self) -> BTreeMap<String, ReturnShape> {
        self.named_map()
    }
}

/// Stored properties (not computed properties) of a type body, in source order.
pub(super) fn stored_properties(body: Node, bytes: &[u8]) -> Vec<ReturnField> {
    let mut fields = Vec::new();
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        if member.kind() != "property_declaration" {
            continue;
        }
        if member.child_by_field_name("computed_value").is_some() {
            continue;
        }
        let names = match member.child_by_field_name("name") {
            Some(name) => node_text(&name, bytes),
            None => continue,
        };
        let annotated = {
            let mut inner = member.walk();
            let found = member
                .named_children(&mut inner)
                .find(|child| child.kind() == "type_annotation")
                .and_then(|annotation| {
                    annotation
                        .child_by_field_name("type")
                        .map(|type_node| strip_type_markers(&node_text(&type_node, bytes)))
                });
            found
        };
        let type_ = annotated.unwrap_or_else(|| "unknown".to_owned());
        for name in names
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            fields.push(ReturnField {
                name: name.to_owned(),
                type_: type_.clone(),
            });
        }
    }
    fields
}

// ---------------------------------------------------------------------------
// Documentation and small helpers
// ---------------------------------------------------------------------------

/// Documentation facts read from the nearest preceding `//`/`///` comment block.
#[derive(Default)]
pub(super) struct DocInfo {
    pub(super) description: Option<String>,
    pub(super) param_descriptions: HashMap<String, String>,
    pub(super) tags: Vec<String>,
}

/// Parse comment text into a description, parameter texts and tags.
pub(super) fn parse_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut line = line.trim();
        for prefix in ["///", "//!", "/*", "*/", "//", "*"] {
            if let Some(rest) = line.strip_prefix(prefix) {
                line = rest.trim();
            }
        }
        line = line.trim_end_matches("*/").trim();
        if !line.is_empty() {
            lines.push(line.to_owned());
        }
    }

    let mut doc = DocInfo::default();
    let mut description_lines = Vec::new();
    for line in lines {
        if let Some(rest) = line.strip_prefix("- Parameter ") {
            if let Some((name, text)) = rest.split_once(':') {
                doc.param_descriptions
                    .insert(name.trim().to_owned(), text.trim().to_owned());
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("@param") {
            let mut words = rest.split_whitespace();
            let name = words.next().unwrap_or_default().to_owned();
            if !name.is_empty() {
                doc.param_descriptions
                    .insert(name, words.collect::<Vec<_>>().join(" "));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("@tags") {
            for tag in rest.split(',') {
                let tag = tag.trim();
                if !tag.is_empty() {
                    doc.tags.push(tag.to_owned());
                }
            }
            continue;
        }
        if !line.starts_with('@') {
            description_lines.push(line);
        }
    }
    if !description_lines.is_empty() {
        doc.description = Some(description_lines.join(" "));
    }
    doc
}

/// Combine the contiguous comment nodes immediately above a declaration.
pub(super) fn leading_swift_doc(
    root: Node,
    declaration_start: usize,
    bytes: &[u8],
) -> Option<String> {
    let mut comments = Vec::new();
    collect_comments(root, declaration_start, bytes, &mut comments);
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

/// Recursive half of [`leading_swift_doc`].
pub(super) fn collect_comments<'tree>(
    node: Node<'tree>,
    limit: usize,
    bytes: &[u8],
    out: &mut Vec<Node<'tree>>,
) {
    if matches!(node.kind(), "comment" | "multiline_comment") && node.end_byte() <= limit {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, limit, bytes, out);
    }
}

/// Walk up through wrappers to the tree root.
pub(super) fn root_of(mut node: Node) -> Node {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}

/// Exact source text of a node, tolerating a slice that is not valid UTF-8.
pub(super) fn node_text(node: &Node, bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned()
}
