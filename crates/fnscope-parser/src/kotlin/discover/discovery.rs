use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::kotlin::kotlin_language;
use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Node kinds that carry a declared type annotation in the `-ng` grammar.
///
/// The `-ng` grammar introduces a visible `type` supertype around
/// `user_type`/`nullable_type`/`non_nullable_type` and renames
/// `not_nullable_type` to `non_nullable_type`.
pub(super) const TYPE_KINDS: &[&str] = &[
    "type",
    "user_type",
    "nullable_type",
    "non_nullable_type",
    "parenthesized_type",
    "function_type",
];

/// Grammar-only wrapper and supertype nodes that hide the payload we filter on.
pub(super) const WRAPPER_KINDS: &[&str] = &[
    "statement",
    "declaration",
    "class_member_declaration",
    "expression",
    "primary_expression",
    "index_expression",
    "annotated_expression",
];

/// Parse one Kotlin source file, or `None` when no tree can be produced.
pub(super) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language = kotlin_language();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one Kotlin file, sorted by `(line, qualified_name)`.
///
/// `relative_path` is accepted for diagnostics only; discovery never invents a
/// package name or fallback description from it.
pub fn discover(source: &str, relative_path: &str) -> Vec<DiscoveredFn> {
    let _ = relative_path;
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return Vec::new(),
    };
    let root = tree.root_node();
    let bytes = source.as_bytes();
    let types = TypeIndex::build(root, bytes).named_map();

    let mut found = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        // `source_file` holds `statement` -> `declaration` -> the real declaration.
        let child = unwrap(child);
        match child.kind() {
            "function_declaration" => {
                record_fn(child, None, FnKind::Declaration, bytes, &types, &mut found);
            }
            "class_declaration" | "object_declaration" => {
                let class_name = declared_name(child, bytes);
                if class_name.is_empty() {
                    continue;
                }
                if child.kind() == "class_declaration" {
                    if let Some(primary) = first_kind(child, "primary_constructor") {
                        record_constructor(primary, &class_name, bytes, &types, &mut found);
                    }
                }
                if let Some(body) = first_kind(child, "class_body") {
                    visit_class_members(body, &class_name, bytes, &types, &mut found);
                    // Companion members belong to the enclosing class, not to a
                    // synthetic "Companion" type, so callers see `Class.method`.
                    let mut companion_cursor = body.walk();
                    for member in body.named_children(&mut companion_cursor) {
                        let member = unwrap(member);
                        if member.kind() == "companion_object" {
                            if let Some(companion_body) = first_kind(member, "class_body") {
                                visit_class_members(
                                    companion_body,
                                    &class_name,
                                    bytes,
                                    &types,
                                    &mut found,
                                );
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

/// Record function and constructor declarations directly inside a class body.
pub(super) fn visit_class_members(
    body: Node<'_>,
    class_name: &str,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        // `class_body` wraps each member in `class_member_declaration`.
        let member = unwrap(member);
        match member.kind() {
            "function_declaration" => {
                record_fn(member, Some(class_name), FnKind::Method, bytes, types, out);
            }
            "secondary_constructor" => {
                record_constructor(member, class_name, bytes, types, out);
            }
            "object_declaration" => {
                let nested_name = declared_name(member, bytes);
                if nested_name.is_empty() {
                    continue;
                }
                if let Some(nested_body) = first_kind(member, "class_body") {
                    visit_class_members(nested_body, &nested_name, bytes, types, out);
                }
            }
            _ => {}
        }
    }
}

/// Build one `DiscoveredFn` from a Kotlin `function_declaration`.
pub(super) fn record_fn(
    node: Node<'_>,
    class_name: Option<&str>,
    kind: FnKind,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let name = declared_name(node, bytes);
    if name.is_empty() {
        return;
    }
    let doc = leading_kotlin_comment(root_of(node), node.start_byte(), bytes)
        .map(|raw| parse_kotlin_doc(&raw))
        .unwrap_or_default();
    let children = children_vec(node);
    let params_node = children
        .iter()
        .find(|child| child.kind() == "function_value_parameters");
    let parameters = params_node
        .map(|list| extract_parameters(*list, bytes, &doc))
        .unwrap_or_default();
    let returns = extract_returns(&children, bytes, types);

    let qualified_name = match class_name {
        Some(class) => format!("{class}.{name}"),
        None => name.clone(),
    };
    let start = node.start_position();
    let end = node.end_position();
    out.push(DiscoveredFn {
        name,
        qualified_name,
        kind,
        line: start.row + 1,
        end_line: end.row + 1,
        source_code: node_text(node, bytes),
        parameters,
        returns,
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        is_async: children.iter().any(|child| {
            child.kind() == "modifiers" && node_text(*child, bytes).contains("suspend")
        }),
        class_name: class_name.map(str::to_string),
    });
}

/// Build one `DiscoveredFn` for a primary or secondary constructor.
pub(super) fn record_constructor(
    node: Node<'_>,
    class_name: &str,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let doc = leading_kotlin_comment(root_of(node), node.start_byte(), bytes)
        .map(|raw| parse_kotlin_doc(&raw))
        .unwrap_or_default();
    let children = children_vec(node);
    let parameters = if node.kind() == "primary_constructor" {
        // The `-ng` grammar wraps primary-constructor parameters in `class_parameters`.
        first_kind(node, "class_parameters")
            .map(|list| extract_parameters(list, bytes, &doc))
            .unwrap_or_default()
    } else {
        children
            .iter()
            .find(|child| child.kind() == "function_value_parameters")
            .map(|list| extract_parameters(*list, bytes, &doc))
            .unwrap_or_default()
    };
    let start = node.start_position();
    let end = node.end_position();
    out.push(DiscoveredFn {
        name: "<init>".to_owned(),
        qualified_name: format!("{class_name}.<init>"),
        kind: FnKind::Method,
        line: start.row + 1,
        end_line: end.row + 1,
        source_code: node_text(node, bytes),
        parameters,
        returns: ReturnShape {
            type_: class_name.to_owned(),
            fields: resolve_fields_from_map(class_name, types),
        },
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        is_async: false,
        class_name: Some(class_name.to_owned()),
    });
}

/// Extract parameters from `parameter` or `class_parameter` children.
///
/// This grammar places `=` and the default expression outside the `parameter`
/// node, and literals such as `null` are anonymous tokens. The text gap up to
/// the next parameter is therefore the only reliable place to read a default.
pub(super) fn extract_parameters(list: Node<'_>, bytes: &[u8], doc: &DocInfo) -> Vec<Parameter> {
    let children = children_vec(list);
    let mut params = Vec::new();
    for (index, child) in children.iter().enumerate() {
        if child.kind() != "parameter" && child.kind() != "class_parameter" {
            continue;
        }
        let name = declared_name(*child, bytes);
        if name.is_empty() {
            continue;
        }
        let type_ = type_child_text(*child, bytes).unwrap_or_else(|| "unknown".to_owned());
        let end = children
            .get(index + 1)
            .filter(|next| next.kind() == "parameter" || next.kind() == "class_parameter")
            .map(|next| next.start_byte())
            .unwrap_or(list.end_byte());
        let gap = String::from_utf8_lossy(&bytes[child.end_byte()..end]);
        let default = gap
            .find('=')
            .map(|at| clean_default(&gap[at + 1..]))
            .filter(|text| !text.is_empty())
            .map(Value::String);
        params.push(Parameter {
            input_id: String::new(),
            name: name.clone(),
            type_,
            required: default.is_none(),
            default_value: default,
            description: doc
                .param_descriptions
                .get(&name)
                .cloned()
                .unwrap_or_default(),
        });
    }
    params
}

/// Read the declared return type that follows the parameter list.
pub(super) fn extract_returns(
    children: &[Node<'_>],
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let params_end = children
        .iter()
        .find(|child| child.kind() == "function_value_parameters")
        .map(|child| child.end_byte())
        .unwrap_or_default();
    let type_text = children
        .iter()
        .find(|child| child.start_byte() >= params_end && is_type_kind(child.kind()))
        .map(|child| normalize_line(&node_text(*child, bytes)))
        .unwrap_or_default();
    if type_text.is_empty() {
        return ReturnShape::default();
    }
    let fields = resolve_fields_from_map(&bare_lookup(&type_text), types);
    ReturnShape {
        type_: type_text,
        fields,
    }
}

/// Index object-shaped types declared in `source` for cross-file return fields.
pub fn collect_types(source: &str) -> BTreeMap<String, ReturnShape> {
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return BTreeMap::new(),
    };
    TypeIndex::build(tree.root_node(), source.as_bytes()).named_map()
}

/// Type declarations of one file, keyed by their declared name.
pub(super) struct TypeIndex {
    pub(super) named: HashMap<String, Vec<ReturnField>>,
    pub(super) aliases: HashMap<String, String>,
}

impl TypeIndex {
    /// Walk the whole tree once so a type declared after its use is still indexed.
    pub(super) fn build(root: Node<'_>, bytes: &[u8]) -> Self {
        let mut index = Self {
            named: HashMap::new(),
            aliases: HashMap::new(),
        };
        index.walk(root, bytes);
        index
    }

    pub(super) fn walk(&mut self, node: Node<'_>, bytes: &[u8]) {
        match node.kind() {
            "class_declaration" | "object_declaration" => self.record_object(node, bytes),
            "type_alias" => self.record_alias(node, bytes),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    /// Index properties and primary-constructor parameters of one object type.
    pub(super) fn record_object(&mut self, node: Node<'_>, bytes: &[u8]) {
        let name = declared_name(node, bytes);
        if name.is_empty() {
            return;
        }
        let mut fields = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            collect_members(child, &mut fields, bytes);
        }
        if let Some(body) = first_kind(node, "class_body") {
            let mut body_cursor = body.walk();
            for member in body.named_children(&mut body_cursor) {
                collect_members(unwrap(member), &mut fields, bytes);
            }
        }
        if !fields.is_empty() {
            self.named.insert(name, fields);
        }
    }

    /// Record a `typealias Name = Target` for later field forwarding.
    pub(super) fn record_alias(&mut self, node: Node<'_>, bytes: &[u8]) {
        // The alias name is the `type` field; the target is a `type` child.
        let name = node
            .child_by_field_name("type")
            .map(|name| normalize_line(&node_text(name, bytes)))
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let children = children_vec(node);
        let target = children
            .iter()
            .rev()
            .find(|child| is_type_kind(child.kind()))
            .map(|child| normalize_line(&node_text(*child, bytes)))
            .unwrap_or_default();
        if !target.is_empty() {
            self.aliases.insert(name, bare_lookup(&target));
        }
    }

    /// Return the contract shape keyed by type name, after resolving local aliases.
    pub(super) fn named_map(&self) -> BTreeMap<String, ReturnShape> {
        let mut resolved = self.named.clone();
        for (alias, target) in &self.aliases {
            if let Some(fields) = resolved.get(target).cloned() {
                resolved.insert(alias.clone(), fields);
            }
        }
        let mut map = BTreeMap::new();
        for (name, fields) in resolved {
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
        map
    }
}

/// Collect fields from a constructor, a primary-constructor parameter or a property.
pub(super) fn collect_members(node: Node<'_>, fields: &mut Vec<ReturnField>, bytes: &[u8]) {
    match node.kind() {
        "class_parameter" => {
            push_field(node, fields, bytes);
        }
        "primary_constructor" | "class_parameters" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                let child = unwrap(child);
                if child.kind() == "class_parameter" {
                    push_field(child, fields, bytes);
                } else if child.kind() == "class_parameters" {
                    collect_members(child, fields, bytes);
                }
            }
        }
        "property_declaration" => {
            if let Some(variable) = first_kind(node, "variable_declaration") {
                push_field(variable, fields, bytes);
            }
        }
        _ => {}
    }
}
