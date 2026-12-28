use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Node kinds that own a callable and may be declared inside a namespace.
pub(super) const TYPE_KINDS: &[&str] = &[
    "class_declaration",
    "struct_declaration",
    "record_declaration",
];

/// Parse one C# source file, or `None` when no tree can be produced.
pub(super) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one source file, sorted by `(line, qualified_name)`.
pub fn discover(source: &str, relative_path: &str) -> Vec<DiscoveredFn> {
    let _ = relative_path; // discovery never fabricates a module path or fallback description
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return Vec::new(),
    };
    let root = tree.root_node();
    let types = type_index(root, source);
    let mut found = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "namespace_declaration" => {
                if let Some(body) = child.child_by_field_name("body") {
                    visit_declaration_list(body, source, &types, &mut found);
                }
            }
            kind if TYPE_KINDS.contains(&kind) => visit_type(child, source, &types, &mut found),
            "global_statement" => visit_global_statement(child, source, &types, &mut found),
            _ => {}
        }
    }
    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

/// Visit the `declaration_list` body of a namespace, without a type qualifier.
pub(super) fn visit_declaration_list(
    body: Node<'_>,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "namespace_declaration" => {
                if let Some(inner) = member.child_by_field_name("body") {
                    visit_declaration_list(inner, source, types, out);
                }
            }
            kind if TYPE_KINDS.contains(&kind) => visit_type(member, source, types, out),
            "method_declaration" => {
                record_member(member, None, FnKind::Method, "returns", source, types, out);
            }
            "constructor_declaration" => {
                record_member(member, None, FnKind::Method, "void", source, types, out);
            }
            // Attributes, fields and other declarations are not callables here.
            _ => {}
        }
    }
}

/// Discover the callables owned by one class, struct or record declaration.
pub(super) fn visit_type(
    node: Node<'_>,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let class_name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, source.as_bytes()))
        .unwrap_or_default();
    if class_name.is_empty() {
        return;
    }
    if let Some(body) = node.child_by_field_name("body") {
        visit_typed_declaration_list(body, &class_name, source, types, out);
    }
    if let Some(primary) = primary_constructor(node) {
        record_primary_constructor(node, primary, &class_name, source, out);
    }
}

/// Visit the members of a type body, qualifying callables with the type name.
pub(super) fn visit_typed_declaration_list(
    body: Node<'_>,
    class_name: &str,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            kind if TYPE_KINDS.contains(&kind) => visit_type(member, source, types, out),
            "method_declaration" => {
                record_member(
                    member,
                    Some(class_name),
                    FnKind::Method,
                    "returns",
                    source,
                    types,
                    out,
                );
            }
            "constructor_declaration" => {
                record_member(
                    member,
                    Some(class_name),
                    FnKind::Method,
                    "void",
                    source,
                    types,
                    out,
                );
            }
            // Properties, fields and nested types are not callables here.
            _ => {}
        }
    }
}

/// First-level local functions in a top-level statement program are callables.
pub(super) fn visit_global_statement(
    node: Node<'_>,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "local_function_statement" => {
                record_local_function(child, "", None, source, types, out);
            }
            "block" => {
                let mut inner = child.walk();
                for statement in child.named_children(&mut inner) {
                    if statement.kind() == "local_function_statement" {
                        record_local_function(statement, "", None, source, types, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The `parameter_list` child used by a class/struct/record primary constructor.
pub(super) fn primary_constructor(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "parameter_list");
    found
}

/// Record a C# 12 primary constructor from a type header.
pub(super) fn record_primary_constructor(
    owner: Node<'_>,
    primary: Node<'_>,
    class_name: &str,
    source: &str,
    out: &mut Vec<DiscoveredFn>,
) {
    let bytes = source.as_bytes();
    let qualified_name = format!("{class_name}.{class_name}");
    let source_code =
        String::from_utf8_lossy(&bytes[owner.start_byte()..primary.end_byte()]).into_owned();
    push_function(
        owner,
        class_name.to_owned(),
        qualified_name,
        FnKind::Method,
        Some(class_name.to_owned()),
        ReturnShape {
            type_: "void".to_owned(),
            fields: Vec::new(),
        },
        extract_parameters(primary, bytes),
        doc_description(source, owner),
        false,
        primary.end_position().row + 1,
        source_code,
        out,
    );
}

/// Record a type member and its first-level local functions.
pub(super) fn record_member(
    node: Node<'_>,
    class_name: Option<&str>,
    kind: FnKind,
    return_field_or_void: &str,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let bytes = source.as_bytes();
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, bytes))
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let qualified_name = match class_name {
        Some(class) => format!("{class}.{name}"),
        None => name.clone(),
    };
    let return_type = if return_field_or_void == "void" {
        "void".to_owned()
    } else {
        node.child_by_field_name(return_field_or_void)
            .map(|node| node_text(&node, bytes).trim().to_owned())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "void".to_owned())
    };
    let returns = ReturnShape {
        fields: resolve_fields_from_map(&return_type, types),
        type_: return_type,
    };
    push_function(
        node,
        name,
        qualified_name.clone(),
        kind,
        class_name.map(str::to_owned),
        returns,
        node.child_by_field_name("parameters")
            .map(|list| extract_parameters(list, bytes))
            .unwrap_or_default(),
        doc_description(source, node),
        is_async(node, bytes),
        node.end_position().row + 1,
        String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned(),
        out,
    );

    if let Some(body) = node.child_by_field_name("body") {
        if body.kind() == "block" {
            let mut cursor = body.walk();
            for statement in body.named_children(&mut cursor) {
                if statement.kind() == "local_function_statement" {
                    record_local_function(
                        statement,
                        &qualified_name,
                        class_name,
                        source,
                        types,
                        out,
                    );
                }
            }
        }
    }
}

/// Record a first-level local function; deeper local functions are not descended into.
pub(super) fn record_local_function(
    node: Node<'_>,
    owner: &str,
    class_name: Option<&str>,
    source: &str,
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let bytes = source.as_bytes();
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, bytes))
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let qualified_name = if owner.is_empty() {
        name.clone()
    } else {
        format!("{owner}.{name}")
    };
    let return_type = node
        .child_by_field_name("type")
        .map(|node| node_text(&node, bytes).trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "void".to_owned());
    let returns = ReturnShape {
        fields: resolve_fields_from_map(&return_type, types),
        type_: return_type,
    };
    push_function(
        node,
        name,
        qualified_name,
        FnKind::Declaration,
        class_name.map(str::to_owned),
        returns,
        node.child_by_field_name("parameters")
            .map(|list| extract_parameters(list, bytes))
            .unwrap_or_default(),
        doc_description(source, node),
        is_async(node, bytes),
        node.end_position().row + 1,
        String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned(),
        out,
    );
}

/// Append one fully built callable; this helper never descends into a body.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_function(
    node: Node<'_>,
    name: String,
    qualified_name: String,
    kind: FnKind,
    class_name: Option<String>,
    returns: ReturnShape,
    parameters: Vec<Parameter>,
    doc_description: Option<String>,
    is_async: bool,
    end_line: usize,
    source_code: String,
    out: &mut Vec<DiscoveredFn>,
) {
    out.push(DiscoveredFn {
        name,
        qualified_name,
        kind,
        line: node.start_position().row + 1,
        end_line,
        source_code,
        parameters,
        returns,
        doc_description,
        tags: Vec::new(),
        is_async,
        class_name,
    });
}

/// Read `parameter` children and their optional `= expression` defaults.
pub(super) fn extract_parameters(list: Node<'_>, bytes: &[u8]) -> Vec<Parameter> {
    let mut params = Vec::new();
    let mut cursor = list.walk();
    for child in list.named_children(&mut cursor) {
        if child.kind() != "parameter" {
            continue;
        }
        let name = match child.child_by_field_name("name") {
            Some(node) => node_text(&node, bytes).trim().to_owned(),
            None => continue,
        };
        if name.is_empty() {
            continue;
        }
        let type_ = child
            .child_by_field_name("type")
            .map(|node| node_text(&node, bytes).trim().to_owned())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "unknown".to_owned());
        let default = value_after_equals(child)
            .map(|node| node_text(&node, bytes).trim().to_owned())
            .filter(|text| !text.is_empty());
        params.push(Parameter {
            input_id: String::new(),
            name,
            type_,
            // Only this parameter's own `?` or `=` makes it optional; a `?`
            // nested inside a generic type argument does not.
            required: default.is_none() && !is_nullable_parameter(child),
            default_value: default.map(Value::String),
            description: String::new(),
        });
    }
    params
}

/// Index property and field declarations of every class, struct and record.
pub fn collect_types(source: &str) -> BTreeMap<String, ReturnShape> {
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return BTreeMap::new(),
    };
    type_index(tree.root_node(), source)
}

/// Build the same-file type index for one parsed tree.
pub(crate) fn type_index(root: Node<'_>, source: &str) -> BTreeMap<String, ReturnShape> {
    let mut map = BTreeMap::new();
    visit_type_index(root, source, &mut map);
    map
}

/// Recursive half of [`type_index`], so nested types are indexed too.
pub(super) fn visit_type_index(
    node: Node<'_>,
    source: &str,
    map: &mut BTreeMap<String, ReturnShape>,
) {
    if TYPE_KINDS.contains(&node.kind()) {
        index_one_type(node, source, map);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_type_index(child, source, map);
    }
}
