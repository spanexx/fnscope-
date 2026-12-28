use fnscope_model::{Parameter, ReturnField, ReturnShape};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind, Lang};

use super::types::*;

/// Parse one source file with the grammar selected by `lang`, or `None` on failure.
pub(super) fn parse_tree(lang: Lang, source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = match lang {
        Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Lang::JavaScript | Lang::Jsx => tree_sitter_javascript::LANGUAGE.into(),
        _ => return None,
    };
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one source file, sorted by `(line, qualified_name)`.
///
/// `relative_path` is intentionally not used to invent a module path or description; the
/// discovery pass reports only facts it can read from the AST.
pub fn discover(lang: Lang, source: &str, relative_path: &str) -> Vec<DiscoveredFn> {
    let _ = relative_path; // discovery never fabricates a module path or fallback description

    let tree = match parse_tree(lang, source) {
        Some(tree) => tree,
        None => return Vec::new(),
    };

    let root = tree.root_node();
    let bytes = source.as_bytes();
    let types = TypeIndex::build(root, bytes).full_map();

    let mut found = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        visit_top_level(child, bytes, &types, &mut found);
    }

    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

// ---------------------------------------------------------------------------
// AST walking
// ---------------------------------------------------------------------------

/// Visit one program-level statement, handling only declaration shapes that can be discovered.
pub(super) fn visit_top_level(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let node = if node.kind() == "export_statement" {
        match node.child_by_field_name("declaration") {
            Some(decl) => decl,
            None => return, // e.g. `export { foo }` — no new callable here
        }
    } else {
        node
    };

    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, bytes))
                .unwrap_or_default();
            if !name.is_empty() {
                record(node, &name, FnKind::Declaration, None, bytes, types, out);
            }
        }
        "class_declaration" | "abstract_class_declaration" => visit_class(node, bytes, types, out),
        "lexical_declaration" | "variable_declaration" => {
            let mut cursor = node.walk();
            for decl in node.named_children(&mut cursor) {
                if decl.kind() != "variable_declarator" {
                    continue;
                }
                let name = decl
                    .child_by_field_name("name")
                    .map(|n| node_text(&n, bytes))
                    .unwrap_or_default();
                let value = match decl.child_by_field_name("value") {
                    Some(value) => value,
                    None => continue,
                };
                let kind = match value.kind() {
                    "arrow_function" | "function_expression" => Some(FnKind::Arrow),
                    _ => None,
                };
                if let (Some(kind), true) = (kind, !name.is_empty()) {
                    record(value, &name, kind, None, bytes, types, out);
                }
            }
        }
        // Any other statement (if/for/expression statements, nested blocks, etc.) is ignored on
        // purpose: a function declared there is not a module-scoped callable.
        _ => {}
    }
}

/// Record the methods and arrow-function fields declared directly inside a class body.
pub(super) fn visit_class(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let class_name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, bytes))
        .unwrap_or_default();
    let body = match node.child_by_field_name("body") {
        Some(body) => body,
        None => return,
    };

    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "method_definition" => {
                let name = member
                    .child_by_field_name("name")
                    .map(|n| node_text(&n, bytes))
                    .unwrap_or_default();
                if !name.is_empty() {
                    record(
                        member,
                        &name,
                        FnKind::Method,
                        Some(&class_name),
                        bytes,
                        types,
                        out,
                    );
                }
            }
            "public_field_definition" => {
                let value = match member.child_by_field_name("value") {
                    Some(value) if value.kind() == "arrow_function" => value,
                    _ => continue,
                };
                let name = member
                    .child_by_field_name("name")
                    .map(|n| node_text(&n, bytes))
                    .unwrap_or_default();
                if !name.is_empty() {
                    record(
                        value,
                        &name,
                        FnKind::Method,
                        Some(&class_name),
                        bytes,
                        types,
                        out,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Build one `DiscoveredFn` from a function node and push it into `out`.
pub(super) fn record(
    node: Node,
    bare_name: &str,
    kind: FnKind,
    class_name: Option<&str>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    // The comment that documents a declaration sits before its whole statement (`export const
    // f = ...`), not before the bare function node, so walk up to the outermost wrapper.
    let doc_start = statement_start(node);
    let root = root_of(node);
    let doc = leading_comment(root, doc_start, bytes)
        .map(|raw| parse_doc(&raw))
        .unwrap_or_default();

    let start = node.start_position();
    let end = node.end_position();
    let qualified_name = match class_name {
        Some(class) => format!("{}.{}", class, bare_name),
        None => bare_name.to_string(),
    };

    out.push(DiscoveredFn {
        name: bare_name.to_string(),
        qualified_name,
        kind,
        line: start.row + 1,
        end_line: end.row + 1,
        source_code: String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()])
            .into_owned(),
        parameters: extract_parameters(node, bytes, &doc),
        returns: extract_returns(node, bytes, types),
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        is_async: is_async(node, bytes),
        class_name: class_name.map(str::to_string),
    });
}

// ---------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------

/// Collect parameters from every parameter-list shape the grammar can produce.
pub(super) fn extract_parameters(node: Node, bytes: &[u8], doc: &DocInfo) -> Vec<Parameter> {
    let mut params = Vec::new();
    if let Some(list) = node.child_by_field_name("parameters") {
        let mut cursor = list.walk();
        for param in list.named_children(&mut cursor) {
            if let Some(parameter) = parse_parameter(param, bytes, doc) {
                params.push(parameter);
            }
        }
    }
    // A single unparenthesized arrow parameter (`x => x + 1`) is stored in the `parameter`
    // field instead of a `formal_parameters` list.
    if let Some(param) = node.child_by_field_name("parameter") {
        if let Some(parameter) = parse_parameter(param, bytes, doc) {
            params.push(parameter);
        }
    }
    params
}

/// Source of the parameter's own name segment, before any type annotation or initializer.
pub(super) fn parameter_head<'a>(node: Node, bytes: &'a [u8]) -> &'a [u8] {
    let end = node
        .child_by_field_name("type")
        .or_else(|| node.child_by_field_name("value"))
        .map(|part| part.start_byte())
        .unwrap_or_else(|| node.end_byte())
        .min(node.end_byte());
    &bytes[node.start_byte()..end]
}

/// Extract one parameter's name, type, required flag, default and JSDoc description.
pub(super) fn parse_parameter(node: Node, bytes: &[u8], doc: &DocInfo) -> Option<Parameter> {
    let name_node = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("pattern"))
        .or_else(|| match node.kind() {
            "identifier"
            | "object_pattern"
            | "array_pattern"
            | "rest_pattern"
            | "shorthand_property_identifier_pattern"
            | "assignment_pattern" => Some(node),
            _ => None,
        })?;
    let name = node_text(&name_node, bytes);
    if name.is_empty() {
        return None;
    }

    let value_node = node.child_by_field_name("value");
    // Only the parameter's own `?` makes it optional. A `?` inside an object type annotation
    // (or an initializer expression) belongs to something else entirely.
    let optional_marker =
        node.kind() == "optional_parameter" || parameter_head(node, bytes).contains(&b'?');
    let required = !optional_marker && value_node.is_none();
    let type_ = match node.child_by_field_name("type") {
        Some(annotation) => strip_colon(&node_text(&annotation, bytes)),
        None => match value_node {
            Some(value) => infer_literal_type(value, bytes).to_string(),
            None => "unknown".to_string(),
        },
    };
    let default_value = match value_node {
        Some(value) => literal_json(value, bytes),
        None => None,
    };
    let description = doc
        .param_descriptions
        .get(&name)
        .cloned()
        .unwrap_or_default();

    Some(Parameter {
        input_id: String::new(),
        name,
        type_,
        required,
        default_value,
        description,
    })
}

/// Infer a coarse type from an initializer literal when no annotation is present.
pub(super) fn infer_literal_type(node: Node, bytes: &[u8]) -> &'static str {
    let text = node_text(&node, bytes);
    let text = text.trim();
    if text.starts_with('"') || text.starts_with('\'') || text.starts_with('`') {
        "string"
    } else if text == "true" || text == "false" {
        "boolean"
    } else if text.starts_with('[') {
        "unknown[]"
    } else if text.starts_with('{') {
        "object"
    } else if text.parse::<i64>().is_ok() || text.parse::<f64>().is_ok() {
        "number"
    } else {
        "unknown"
    }
}

/// Parse a literal initializer into the model's JSON value type.
pub(super) fn literal_json(node: Node, bytes: &[u8]) -> Option<serde_json::Value> {
    let raw = node_text(&node, bytes);
    let text = raw.trim();

    let quoted = (text.starts_with('"') && text.ends_with('"') && text.len() >= 2)
        || (text.starts_with('\'') && text.ends_with('\'') && text.len() >= 2)
        || (text.starts_with('`') && text.ends_with('`') && text.len() >= 2);
    if quoted {
        return Some(serde_json::Value::String(unescape(
            &text[1..text.len() - 1],
        )));
    }
    match text {
        "true" => return Some(serde_json::Value::Bool(true)),
        "false" => return Some(serde_json::Value::Bool(false)),
        _ => {}
    }
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    if let Ok(n) = cleaned.parse::<i64>() {
        return Some(serde_json::Value::from(n));
    }
    if let Ok(n) = cleaned.parse::<f64>() {
        return Some(serde_json::Value::from(n));
    }
    None
}

/// Decode the common escape sequences found in string literals.
pub(super) fn unescape(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('`') => out.push('`'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Returns and type members
// ---------------------------------------------------------------------------

/// Collects object-shaped type aliases and interfaces from one source file.
///
/// The returned map is keyed by type name and can be shared across files to resolve
/// return fields for types declared elsewhere through the adapter registry.
pub fn collect_types(lang: Lang, source: &str) -> BTreeMap<String, ReturnShape> {
    let tree = match parse_tree(lang, source) {
        Some(tree) => tree,
        None => return BTreeMap::new(),
    };
    TypeIndex::build(tree.root_node(), source.as_bytes()).named_map()
}

/// Read the declared return type and, when it names a known type, its member fields.
pub(super) fn extract_returns(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let type_ = node
        .child_by_field_name("return_type")
        .map(|n| strip_colon(&node_text(&n, bytes)))
        .unwrap_or_default();
    let fields = if type_.is_empty() {
        vec![]
    } else {
        resolve_fields_from_map(&type_, types)
    };
    ReturnShape { type_, fields }
}

/// Index of named type aliases/interfaces and inline object types used for return fields.
pub(super) struct TypeIndex {
    pub(super) named: HashMap<String, Vec<ReturnField>>,
    pub(super) objects: HashMap<String, Vec<ReturnField>>,
}
