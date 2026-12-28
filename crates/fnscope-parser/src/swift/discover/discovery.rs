use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Parse one Swift source file, or `None` when the grammar rejects it.
pub(super) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_swift::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every callable in one source file, sorted by `(line, qualified_name)`.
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
// Declaration visitors
// ---------------------------------------------------------------------------

/// Visit one source-file child, recording only items that can declare a callable.
pub(super) fn visit_top_level(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    match node.kind() {
        "function_declaration" => {
            record_fn(node, FnKind::Declaration, None, bytes, types, out);
        }
        "class_declaration" => visit_type(node, bytes, types, out),
        // Imports, protocols, globals and every other item are not callables.
        _ => {}
    }
}

/// Record direct methods and initializers of a `class`/`struct`/`actor`/`extension`.
pub(super) fn visit_type(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let kind = node
        .child_by_field_name("declaration_kind")
        .map(|n| node_text(&n, bytes))
        .unwrap_or_default();
    if !matches!(kind.as_str(), "class" | "struct" | "actor" | "extension") {
        return;
    }
    let type_name = match node.child_by_field_name("name") {
        Some(name) => node_text(&name, bytes),
        None => return,
    };
    if type_name.is_empty() {
        return;
    }
    let body = match node.child_by_field_name("body") {
        Some(body) => body,
        None => return,
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        // Only direct type-body children are members; local functions nested in
        // a method body never reach this loop.
        match member.kind() {
            "function_declaration" => {
                record_fn(member, FnKind::Method, Some(&type_name), bytes, types, out);
            }
            "init_declaration" => {
                record_fn(member, FnKind::Method, Some(&type_name), bytes, types, out);
            }
            _ => {}
        }
    }
}

/// Build one `DiscoveredFn` from a Swift function or initializer declaration.
pub(super) fn record_fn(
    node: Node,
    kind: FnKind,
    class_name: Option<&str>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, bytes))
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }

    let root = root_of(node);
    let doc = leading_swift_doc(root, node.start_byte(), bytes)
        .map(|raw| parse_doc(&raw))
        .unwrap_or_default();

    let start = node.start_position();
    let end = node.end_position();
    let qualified_name = match class_name {
        Some(class) => format!("{}.{}", class, name),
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
        returns: extract_returns(node, bytes, types),
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        is_async: is_async(node, bytes),
        class_name: class_name.map(str::to_string),
    });
}

// ---------------------------------------------------------------------------
// Parameters and returns
// ---------------------------------------------------------------------------

/// Collect named parameters, their external labels, declared types and defaults.
///
/// Swift default values are `default_value` fields on the function node, not on
/// the `parameter` child, so each default is located by scanning the source gap
/// after its parameter and before the next parameter (or the body).
pub(super) fn extract_parameters(node: Node, bytes: &[u8], doc: &DocInfo) -> Vec<Parameter> {
    let mut cursor = node.walk();
    let parameter_nodes: Vec<Node> = node
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "parameter")
        .collect();
    if parameter_nodes.is_empty() {
        return Vec::new();
    }

    let body_start = node
        .child_by_field_name("body")
        .map(|n| n.start_byte())
        .unwrap_or(node.end_byte());
    let return_start = node
        .child_by_field_name("return_type")
        .map(|n| n.start_byte())
        .unwrap_or(usize::MAX);

    let mut params = Vec::new();
    for (index, param) in parameter_nodes.iter().enumerate() {
        let name = param
            .child_by_field_name("name")
            .map(|n| node_text(&n, bytes))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let external = param
            .child_by_field_name("external_name")
            .map(|n| node_text(&n, bytes))
            .unwrap_or_default();
        let type_ = param
            .child_by_field_name("type")
            .map(|n| strip_type_markers(&node_text(&n, bytes)))
            .unwrap_or_else(|| "unknown".to_string());

        let mut description = doc
            .param_descriptions
            .get(&name)
            .cloned()
            .unwrap_or_default();
        if !external.is_empty() && external != name {
            let note = format!("external label: {}", external);
            description = if description.is_empty() {
                note
            } else {
                format!("{}; {}", description, note)
            };
        }

        // A last parameter's gap still contains the `)` closing the parameter
        // list; an earlier parameter's gap ends at the next parameter instead.
        let (boundary, closes_parameter_list) = if index + 1 < parameter_nodes.len() {
            (parameter_nodes[index + 1].start_byte(), false)
        } else {
            (body_start.min(return_start).min(node.end_byte()), true)
        };
        let default = default_after(param.end_byte(), boundary, closes_parameter_list, bytes);
        params.push(Parameter {
            input_id: String::new(),
            name,
            type_,
            required: default.is_none(),
            default_value: default,
            description,
        });
    }
    params
}

/// Read a `= expression` default from the source gap following one parameter.
///
/// The gap for the final parameter includes the `)` that closes the parameter
/// list, so that delimiter is used as the value boundary. Gaps ending at the
/// next parameter never contain that delimiter.
pub(super) fn default_after(
    after: usize,
    boundary: usize,
    closes_parameter_list: bool,
    bytes: &[u8],
) -> Option<Value> {
    if boundary <= after {
        return None;
    }
    let segment = &bytes[after..boundary];
    let equals = segment.iter().position(|byte| *byte == b'=')?;
    let value_start = after + equals + 1;
    let value_end = if closes_parameter_list {
        // The last `)` before the body/return type is the list delimiter, even
        // when the literal itself contains parentheses or quoted `)` characters.
        segment
            .iter()
            .rposition(|byte| *byte == b')')
            .map(|index| after + index)
            .filter(|index| *index >= value_start)
            .unwrap_or(boundary)
    } else {
        boundary
    };
    let raw = String::from_utf8_lossy(&bytes[value_start..value_end]);
    let text = raw.trim().trim_end_matches(',').trim();
    if text.is_empty() {
        return None;
    }
    Some(default_json(text))
}

/// Render a simple Swift literal default as a deterministic JSON value.
pub(super) fn default_json(text: &str) -> Value {
    match text {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        "nil" => return Value::Null,
        _ => {}
    }
    if let Ok(number) = text.parse::<i64>() {
        return Value::Number(number.into());
    }
    if let Ok(number) = text.parse::<f64>() {
        if let Some(number) = serde_json::Number::from_f64(number) {
            return Value::Number(number);
        }
    }
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        return Value::String(unescape_string(&text[1..text.len() - 1]));
    }
    Value::String(text.to_owned())
}

/// Decode the escapes a Swift string literal may carry into a JSON string.
pub(super) fn unescape_string(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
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

/// Keep the declared Swift type readable, dropping only `inout` modifiers.
pub(super) fn strip_type_markers(text: &str) -> String {
    let mut rest = text.trim();
    if let Some(next) = rest.strip_prefix("inout ") {
        rest = next.trim_start();
    }
    rest.to_owned()
}

/// Read the declared return type (after `->`) and resolve its known fields.
pub(super) fn extract_returns(
    node: Node,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let type_ = node
        .child_by_field_name("return_type")
        .map(|n| strip_arrow(&node_text(&n, bytes)))
        .unwrap_or_default();
    let fields = if type_.is_empty() {
        Vec::new()
    } else {
        resolve_fields_from_map(&type_, types)
    };
    ReturnShape { type_, fields }
}

/// Remove a leading `->` and surrounding whitespace from a return-type slice.
pub(super) fn strip_arrow(text: &str) -> String {
    text.trim()
        .trim_start_matches("->")
        .trim()
        .trim_start_matches("inout ")
        .trim()
        .to_owned()
}

/// True when `async` appears in the header rather than in the function body.
pub(super) fn is_async(node: Node, bytes: &[u8]) -> bool {
    let body_start = node
        .child_by_field_name("body")
        .map(|n| n.start_byte())
        .unwrap_or(node.end_byte());
    let header =
        String::from_utf8_lossy(&bytes[node.start_byte()..body_start]).to_ascii_lowercase();
    header.split_whitespace().any(|word| word == "async")
}

// ---------------------------------------------------------------------------
// Type index
// ---------------------------------------------------------------------------

/// Index structs (and classes/actors) and type aliases for return fields.
pub fn collect_types(source: &str) -> BTreeMap<String, ReturnShape> {
    let tree = match parse_tree(source) {
        Some(tree) => tree,
        None => return BTreeMap::new(),
    };
    TypeIndex::build(tree.root_node(), source.as_bytes()).named_map()
}

/// Index of Swift named types used for return fields.
pub(super) struct TypeIndex {
    /// Stored properties of named types, in source order.
    pub(super) named: HashMap<String, Vec<ReturnField>>,
    /// Type aliases keyed by alias name, with the aliased type text as value.
    pub(super) aliases: HashMap<String, String>,
}
