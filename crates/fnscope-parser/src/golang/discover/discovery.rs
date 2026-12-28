use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Parse one Go source file, or `None` when no tree can be produced.
pub(super) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_go::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one Go file, sorted by `(line, qualified_name)`.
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
        match child.kind() {
            "function_declaration" => {
                record_go_fn(child, FnKind::Declaration, None, bytes, &types, &mut found);
            }
            "method_declaration" => {
                let receiver = receiver_type(child, bytes);
                if receiver.is_empty() {
                    continue;
                }
                record_go_fn(
                    child,
                    FnKind::Method,
                    Some(&receiver),
                    bytes,
                    &types,
                    &mut found,
                );
            }
            _ => {}
        }
    }
    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

/// The bare receiver type of a method, so `func (s *Service)` indexes as `Service`.
pub(super) fn receiver_type(node: Node<'_>, bytes: &[u8]) -> String {
    let receiver = match node.child_by_field_name("receiver") {
        Some(receiver) => receiver,
        None => return String::new(),
    };
    let mut cursor = receiver.walk();
    for declaration in receiver.named_children(&mut cursor) {
        if declaration.kind() != "parameter_declaration" {
            continue;
        }
        if let Some(type_node) = declaration.child_by_field_name("type") {
            let bare = bare_go_type(&node_text(type_node, bytes));
            if !bare.is_empty() {
                return bare;
            }
        }
    }
    String::new()
}

/// Build one `DiscoveredFn` from a Go function or method declaration.
pub(super) fn record_go_fn(
    node: Node<'_>,
    kind: FnKind,
    class_name: Option<&str>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(name, bytes))
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let doc = leading_go_comment(root_of(node), node.start_byte(), bytes)
        .map(|raw| parse_go_doc(&raw))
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
        parameters: extract_go_parameters(node, bytes, &doc),
        returns: extract_go_returns(node, bytes, types),
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        // Go has no async keyword; goroutines are statements, not function kinds.
        is_async: false,
        class_name: class_name.map(str::to_string),
    });
}

/// Collect named parameters, expanding grouped declarations such as `a, b int`.
pub(super) fn extract_go_parameters(node: Node<'_>, bytes: &[u8], doc: &DocInfo) -> Vec<Parameter> {
    let mut params = Vec::new();
    let list = match node.child_by_field_name("parameters") {
        Some(list) => list,
        None => return params,
    };
    let mut cursor = list.walk();
    for declaration in list.named_children(&mut cursor) {
        if declaration.kind() != "parameter_declaration" {
            continue;
        }
        let type_ = declaration
            .child_by_field_name("type")
            .map(|type_node| normalize_line(&node_text(type_node, bytes)))
            .unwrap_or_else(|| "unknown".to_owned());
        let mut names_cursor = declaration.walk();
        for name_node in declaration.children_by_field_name("name", &mut names_cursor) {
            let name = normalize_line(&node_text(name_node, bytes));
            if name.is_empty() {
                continue; // an unnamed Go parameter has no contract name to report
            }
            let description = doc
                .param_descriptions
                .get(&name)
                .cloned()
                .unwrap_or_default();
            params.push(Parameter {
                input_id: String::new(),
                name,
                type_: type_.clone(),
                required: true,
                default_value: None,
                description,
            });
        }
    }
    params
}

/// Read the declared result: one type, a parenthesized list, or named results.
pub(super) fn extract_go_returns(
    node: Node<'_>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let result = match node.child_by_field_name("result") {
        Some(result) => result,
        None => return ReturnShape::default(),
    };
    if result.kind() == "parameter_list" {
        let mut fields = Vec::new();
        let mut type_texts = Vec::new();
        let mut cursor = result.walk();
        for declaration in result.named_children(&mut cursor) {
            if declaration.kind() != "parameter_declaration" {
                continue;
            }
            let type_ = declaration
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, bytes)))
                .unwrap_or_else(|| "unknown".to_owned());
            type_texts.push(type_.clone());
            let mut names_cursor = declaration.walk();
            for name_node in declaration.children_by_field_name("name", &mut names_cursor) {
                let name = normalize_line(&node_text(name_node, bytes));
                if !name.is_empty() {
                    fields.push(ReturnField {
                        name,
                        type_: type_.clone(),
                    });
                }
            }
        }
        let type_ = if type_texts.is_empty() {
            "void".to_owned()
        } else {
            format!("({})", type_texts.join(", "))
        };
        return ReturnShape { type_, fields };
    }

    let type_ = normalize_line(&node_text(result, bytes));
    if type_.is_empty() {
        return ReturnShape::default();
    }
    // Hand Go-specific prefixes to the shared resolver, which keeps the full
    // declared text while looking up fields by the bare type name.
    let fields = resolve_fields_from_map(&go_type_lookup_name(&type_), types);
    ReturnShape { type_, fields }
}

/// Index Go structs, interfaces and simple aliases for cross-file return fields.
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
        if node.kind() == "type_spec" {
            self.record_type_spec(node, bytes);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    pub(super) fn record_type_spec(&mut self, node: Node<'_>, bytes: &[u8]) {
        let (name, target) = match (
            node.child_by_field_name("name"),
            node.child_by_field_name("type"),
        ) {
            (Some(name), Some(target)) => (node_text(name, bytes), target),
            _ => return,
        };
        let name = bare_go_type(&name);
        if name.is_empty() {
            return;
        }
        match target.kind() {
            "struct_type" => {
                let fields = self.fields_from_struct(target, bytes);
                self.named.insert(name, fields);
            }
            "interface_type" => {
                let fields = self.fields_from_interface(target, bytes);
                self.named.insert(name, fields);
            }
            _ => {
                self.aliases
                    .insert(name, go_type_lookup_name(&node_text(target, bytes)));
            }
        }
    }

    /// Named fields of a Go struct, including grouped `a, b int` declarations.
    pub(super) fn fields_from_struct(&self, node: Node<'_>, bytes: &[u8]) -> Vec<ReturnField> {
        let mut fields = Vec::new();
        // Go 0.25 wraps struct fields in a `field_declaration_list`.
        let mut cursor = node.walk();
        let container = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "field_declaration_list")
            .unwrap_or(node);
        let mut fields_cursor = container.walk();
        for member in container.named_children(&mut fields_cursor) {
            if member.kind() != "field_declaration" {
                continue;
            }
            let type_ = member
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, bytes)))
                .unwrap_or_default();
            if type_.is_empty() {
                continue; // an embedded field has no contract-visible name
            }
            let mut names_cursor = member.walk();
            for name_node in member.children_by_field_name("name", &mut names_cursor) {
                let name = normalize_line(&node_text(name_node, bytes));
                if !name.is_empty() {
                    fields.push(ReturnField {
                        name,
                        type_: type_.clone(),
                    });
                }
            }
        }
        fields
    }

    /// Interface methods become fields whose type is a compact Go signature.
    pub(super) fn fields_from_interface(&self, node: Node<'_>, bytes: &[u8]) -> Vec<ReturnField> {
        let mut fields = Vec::new();
        let mut cursor = node.walk();
        for member in node.named_children(&mut cursor) {
            if member.kind() != "method_elem" {
                continue;
            }
            let name = member
                .child_by_field_name("name")
                .map(|name| normalize_line(&node_text(name, bytes)))
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            fields.push(ReturnField {
                name,
                type_: go_method_signature(member, bytes),
            });
        }
        fields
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

/// Compact signature of an interface method, used as a `ReturnField` type.
pub(super) fn go_method_signature(node: Node<'_>, bytes: &[u8]) -> String {
    let params = node
        .child_by_field_name("parameters")
        .map(|list| parameter_types(list, bytes).join(", "))
        .unwrap_or_default();
    let result = match node.child_by_field_name("result") {
        Some(result) if result.kind() == "parameter_list" => {
            let types = parameter_types(result, bytes);
            if types.is_empty() {
                String::new()
            } else {
                format!(" ({})", types.join(", "))
            }
        }
        Some(result) => {
            let text = normalize_line(&node_text(result, bytes));
            if text.is_empty() {
                String::new()
            } else {
                format!(" {text}")
            }
        }
        None => String::new(),
    };
    format!("func({params}){result}")
}

/// Declared types of a Go `parameter_list`, in source order.
pub(super) fn parameter_types(list: Node<'_>, bytes: &[u8]) -> Vec<String> {
    let mut types = Vec::new();
    let mut cursor = list.walk();
    for declaration in list.named_children(&mut cursor) {
        if declaration.kind() != "parameter_declaration" {
            continue;
        }
        if let Some(type_node) = declaration.child_by_field_name("type") {
            let text = normalize_line(&node_text(type_node, bytes));
            if !text.is_empty() {
                types.push(text);
            }
        }
    }
    types
}

// ---------------------------------------------------------------------------
// Documentation and small helpers
// ---------------------------------------------------------------------------

/// Documentation facts read from the nearest contiguous leading comment.
#[derive(Default)]
pub(super) struct DocInfo {
    pub(super) description: Option<String>,
    pub(super) param_descriptions: HashMap<String, String>,
    pub(super) tags: Vec<String>,
}
