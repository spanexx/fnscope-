use fnscope_model::{Parameter, ReturnField, ReturnShape};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind, Lang};

use super::discovery::*;

impl TypeIndex {
    /// Walk the whole tree once so a type declared after its use is still resolvable.
    pub(super) fn build(root: Node, bytes: &[u8]) -> Self {
        let mut index = Self {
            named: HashMap::new(),
            objects: HashMap::new(),
        };
        index.walk(root, bytes);
        index
    }

    pub(super) fn walk(&mut self, node: Node, bytes: &[u8]) {
        match node.kind() {
            "type_alias_declaration" => {
                if let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ) {
                    let fields = self.fields_from_type(value, bytes);
                    self.named.insert(node_text(&name, bytes), fields);
                }
            }
            "interface_declaration" => {
                if let (Some(name), Some(body)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("body"),
                ) {
                    let fields = self.fields_from_container(body, bytes);
                    self.named.insert(node_text(&name, bytes), fields);
                }
            }
            "object_type" => {
                let fields = self.fields_from_container(node, bytes);
                self.objects.insert(node_text(&node, bytes), fields);
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    pub(super) fn fields_from_type(&self, node: Node, bytes: &[u8]) -> Vec<ReturnField> {
        if node.kind() == "object_type" {
            return self.fields_from_container(node, bytes);
        }
        let mut fields = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "object_type" {
                fields.extend(self.fields_from_container(child, bytes));
            }
        }
        fields
    }

    pub(super) fn fields_from_container(&self, node: Node, bytes: &[u8]) -> Vec<ReturnField> {
        let mut fields = Vec::new();
        let mut cursor = node.walk();
        for member in node.named_children(&mut cursor) {
            if member.kind() == "property_signature" {
                if let (Some(name), Some(type_node)) = (
                    member.child_by_field_name("name"),
                    member.child_by_field_name("type"),
                ) {
                    fields.push(ReturnField {
                        name: node_text(&name, bytes),
                        type_: strip_colon(&node_text(&type_node, bytes)),
                    });
                }
            }
        }
        fields
    }

    /// Object-shaped aliases and interfaces keyed by their declared name.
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
        map
    }

    /// The named types plus inline object types keyed by their exact source text.
    pub(super) fn full_map(&self) -> BTreeMap<String, ReturnShape> {
        let mut map = self.named_map();
        for (text, fields) in &self.objects {
            if !fields.is_empty() {
                map.insert(
                    text.clone(),
                    ReturnShape {
                        type_: text.clone(),
                        fields: fields.clone(),
                    },
                );
            }
        }
        map
    }
}

// ---------------------------------------------------------------------------
// Documentation and small helpers
// ---------------------------------------------------------------------------

/// Documentation facts read from the nearest preceding comment.
#[derive(Default)]
pub(super) struct DocInfo {
    pub(super) description: Option<String>,
    pub(super) param_descriptions: HashMap<String, String>,
    pub(super) tags: Vec<String>,
}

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
