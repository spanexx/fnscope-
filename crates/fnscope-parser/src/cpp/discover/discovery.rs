use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Parse one C++ source file, or `None` when the grammar cannot be loaded.
pub(crate) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_cpp::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one C++ file, sorted by `(line, qualified_name)`.
///
/// `relative_path` is accepted for diagnostics only; discovery never invents a
/// module path or fallback description from it.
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
        match child.kind() {
            "function_definition" => record_top_level(child, bytes, &types, &mut found),
            "class_specifier" | "struct_specifier" => {
                if let Some(class) = specifier_name(child, bytes) {
                    visit_class_body(child, &class, bytes, &types, &mut found);
                }
            }
            _ => {}
        }
    }

    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

/// Record a top-level definition as a free function or a scoped class member.
pub(super) fn record_top_level(
    node: Node<'_>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let declarator = match find_function_declarator(node) {
        Some(declarator) => declarator,
        None => return,
    };
    let (name, scope) = declarator_identity(declarator, bytes);
    if name.is_empty() {
        return;
    }
    match scope {
        Some(class) => record_fn(node, name, FnKind::Method, Some(&class), bytes, types, out),
        None => record_fn(node, name, FnKind::Declaration, None, bytes, types, out),
    }
}

/// Visit the members of one `field_declaration_list`, skipping nested bodies.
pub(super) fn visit_class_body(
    class_node: Node<'_>,
    class: &str,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let body = match class_node.child_by_field_name("body") {
        Some(body) if body.kind() == "field_declaration_list" => body,
        _ => return,
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        let recordable = match member.kind() {
            "function_definition" => true,
            // A bodyless method has a return type (`field_declaration`); a
            // constructor has none (`declaration`). Both wrap a function declarator.
            "field_declaration" | "declaration" => find_function_declarator(member).is_some(),
            _ => false,
        };
        if !recordable {
            continue;
        }
        let declarator = match find_function_declarator(member) {
            Some(declarator) => declarator,
            None => continue,
        };
        let (name, _) = declarator_identity(declarator, bytes);
        record_fn(member, name, FnKind::Method, Some(class), bytes, types, out);
    }
}

/// Build one `DiscoveredFn` from a C++ definition or member declaration.
pub(super) fn record_fn(
    node: Node<'_>,
    name: String,
    kind: FnKind,
    class_name: Option<&str>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    if name.is_empty() {
        return;
    }
    let declarator = find_function_declarator(node);
    let doc_start = node.start_byte();
    let doc = leading_cpp_comment(root_of(node), doc_start, bytes)
        .map(|raw| parse_cpp_doc(&raw))
        .unwrap_or_default();
    let start = node.start_position();
    let end = node.end_position();
    let qualified_name = match class_name {
        Some(class) => format!("{class}.{name}"),
        None => name.clone(),
    };

    out.push(DiscoveredFn {
        name,
        qualified_name,
        kind,
        line: start.row + 1,
        end_line: end.row + 1,
        source_code: String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()])
            .into_owned(),
        parameters: extract_parameters(node, bytes, &doc),
        returns: extract_return(node, declarator, bytes, types),
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        // C++ coroutines are statements, not a different function kind.
        is_async: false,
        class_name: class_name.map(str::to_string),
    });
}

/// Find the `function_declarator` below a node without entering its body.
pub(crate) fn find_function_declarator(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "function_declarator" {
        return Some(node);
    }
    if matches!(node.kind(), "compound_statement" | "parameter_list") {
        return None;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_function_declarator(child) {
            return Some(found);
        }
    }
    None
}

/// Read `(member name, optional owning class)` from a function declarator.
pub(crate) fn declarator_identity(node: Node<'_>, bytes: &[u8]) -> (String, Option<String>) {
    let node = if node.kind() == "function_declarator" {
        match node.child_by_field_name("declarator") {
            Some(inner) => inner,
            None => return (String::new(), None),
        }
    } else {
        node
    };

    if node.kind() == "qualified_identifier" {
        let name = {
            let mut cursor = node.walk();
            // Bind the consumer so the iterator temporary drops before `cursor`.
            let found = node
                .children_by_field_name("name", &mut cursor)
                .last()
                .map(|last| bare_cpp_name(&node_text(last, bytes)))
                .unwrap_or_default();
            found
        };
        let scope = node
            .child_by_field_name("scope")
            .map(|scope| bare_cpp_name(&node_text(scope, bytes)))
            .filter(|scope| !scope.is_empty());
        return (name, scope);
    }

    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier" | "operator_name" | "destructor_name"
    ) {
        return (node_text(node, bytes).trim().to_owned(), None);
    }

    if matches!(
        node.kind(),
        "pointer_declarator"
            | "reference_declarator"
            | "parenthesized_declarator"
            | "attributed_declarator"
            | "array_declarator"
    ) {
        if let Some(inner) = node.child_by_field_name("declarator") {
            return declarator_identity(inner, bytes);
        }
    }

    if node.kind() == "template_function" {
        if let Some(name) = node.child_by_field_name("name") {
            return (bare_cpp_name(&node_text(name, bytes)), None);
        }
    }

    (node_text(node, bytes).trim().to_owned(), None)
}

/// The declared name of a `class_specifier` or `struct_specifier`.
pub(super) fn specifier_name(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    node.child_by_field_name("name")
        .map(|name| bare_cpp_name(&node_text(name, bytes)))
        .filter(|name| !name.is_empty())
}

/// Collect named parameters, including defaults on `optional_parameter_declaration`.
pub(super) fn extract_parameters(node: Node<'_>, bytes: &[u8], doc: &DocInfo) -> Vec<Parameter> {
    let declarator = match find_function_declarator(node) {
        Some(declarator) => declarator,
        None => return Vec::new(),
    };
    let list = match declarator.child_by_field_name("parameters") {
        Some(list) => list,
        None => return Vec::new(),
    };
    let mut params = Vec::new();
    let mut cursor = list.walk();
    for declaration in list.named_children(&mut cursor) {
        if !matches!(
            declaration.kind(),
            "parameter_declaration" | "optional_parameter_declaration"
        ) {
            continue;
        }
        let name = declaration
            .child_by_field_name("declarator")
            .map(|declarator| declarator_identity(declarator, bytes).0)
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let type_ = declaration
            .child_by_field_name("type")
            .map(|type_node| normalize_line(&node_text(type_node, bytes)))
            .unwrap_or_else(|| "unknown".to_owned());
        let (required, default_value) = if declaration.kind() == "optional_parameter_declaration" {
            (
                false,
                declaration
                    .child_by_field_name("default_value")
                    .and_then(|value| default_value_json(value, bytes)),
            )
        } else {
            (true, None)
        };
        params.push(Parameter {
            input_id: String::new(),
            name: name.clone(),
            type_,
            required,
            default_value,
            description: doc
                .param_descriptions
                .get(&name)
                .cloned()
                .unwrap_or_default(),
        });
    }
    params
}

/// Convert a default-expression node into a stable JSON value.
pub(super) fn default_value_json(node: Node<'_>, bytes: &[u8]) -> Option<Value> {
    let text = node_text(node, bytes);
    let trimmed = text.trim();
    match node.kind() {
        "string_literal" | "char_literal" => Some(Value::String(unquote(trimmed))),
        "number_literal" => serde_json::from_str::<Value>(trimmed).ok(),
        _ if trimmed == "true" || trimmed == "false" => serde_json::from_str::<Value>(trimmed).ok(),
        _ if trimmed.parse::<f64>().is_ok() => serde_json::from_str::<Value>(trimmed).ok(),
        _ if trimmed.is_empty() => None,
        _ => Some(Value::String(trimmed.to_owned())),
    }
}

/// Read the declared return type, including a trailing `-> Type` annotation.
pub(super) fn extract_return(
    node: Node<'_>,
    declarator: Option<Node<'_>>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let mut type_ = node
        .child_by_field_name("type")
        .map(|type_node| normalize_line(&node_text(type_node, bytes)))
        .unwrap_or_default();
    if type_.is_empty() || type_ == "auto" {
        if let Some(declarator) = declarator {
            let mut cursor = declarator.walk();
            for child in declarator.named_children(&mut cursor) {
                if child.kind() == "trailing_return_type" {
                    let raw = normalize_line(&node_text(child, bytes));
                    type_ = raw.trim_start_matches("->").trim().to_owned();
                    break;
                }
            }
        }
    }
    if type_.is_empty() || type_ == "auto" {
        return ReturnShape::default();
    }
    if type_ == "void" {
        return ReturnShape {
            type_: "void".to_owned(),
            fields: Vec::new(),
        };
    }
    let fields = resolve_fields_from_map(&cpp_type_lookup_name(&type_), types);
    ReturnShape { type_, fields }
}

/// Index class/struct fields and `typedef`/`using` aliases for cross-file returns.
///
/// The map is keyed by declared type name and can be shared across files so a
/// return type declared elsewhere still resolves its fields.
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
