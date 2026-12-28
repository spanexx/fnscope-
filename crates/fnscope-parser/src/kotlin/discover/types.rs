use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::kotlin::kotlin_language;
use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Add one `identifier` and its declared type as a return field.
pub(super) fn push_field(node: Node<'_>, fields: &mut Vec<ReturnField>, bytes: &[u8]) {
    let name = declared_name(node, bytes);
    if name.is_empty() {
        return;
    }
    let type_ = type_child_text(node, bytes).unwrap_or_else(|| "unknown".to_owned());
    fields.push(ReturnField { name, type_ });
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

/// Parse a Kotlin comment block into a description, `@param` texts and `@tags` values.
pub(super) fn parse_kotlin_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut line = line.trim();
        for prefix in ["//", "/**", "*/", "*"] {
            if let Some(rest) = line.strip_prefix(prefix) {
                line = rest.trim();
            }
        }
        if !line.is_empty() {
            lines.push(line.to_owned());
        }
    }

    let mut doc = DocInfo::default();
    let mut description = Vec::new();
    for line in lines {
        if let Some(rest) = line.strip_prefix("@param") {
            let mut words = rest.split_whitespace();
            let name = words
                .next()
                .unwrap_or_default()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned();
            let detail = words.collect::<Vec<_>>().join(" ");
            if !name.is_empty() {
                doc.param_descriptions.insert(name, detail);
            }
        } else if let Some(rest) = line.strip_prefix("@tags") {
            for tag in rest.split(',') {
                let tag = tag.trim();
                if !tag.is_empty() {
                    doc.tags.push(tag.to_owned());
                }
            }
        } else if !line.starts_with('@') {
            description.push(line);
        }
    }
    if !description.is_empty() {
        doc.description = Some(description.join(" "));
    }
    doc
}

/// Combine the contiguous `//` or `/** */` comments above a declaration.
pub(super) fn leading_kotlin_comment(
    root: Node<'_>,
    declaration_start: usize,
    bytes: &[u8],
) -> Option<String> {
    let mut comments = Vec::new();
    collect_comments(root, declaration_start, &mut comments);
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
        raw.push_str(&node_text(comment, bytes));
        raw.push('\n');
    }
    Some(raw)
}

/// Recursive half of [`leading_kotlin_comment`]; only comments above the limit qualify.
pub(super) fn collect_comments<'tree>(node: Node<'tree>, limit: usize, out: &mut Vec<Node<'tree>>) {
    if matches!(node.kind(), "line_comment" | "block_comment") && node.end_byte() <= limit {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, limit, out);
    }
}

/// Walk up through wrappers so a documented declaration uses its own start byte.
pub(super) fn root_of<'tree>(mut node: Node<'tree>) -> Node<'tree> {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}

/// Descend through `-ng` wrapper/supertype nodes to the payload they contain.
pub(super) fn unwrap(node: Node<'_>) -> Node<'_> {
    let mut current = node;
    while WRAPPER_KINDS.contains(&current.kind()) {
        let child = children_vec(current)
            .into_iter()
            .find(|child| !matches!(child.kind(), "line_comment" | "block_comment"));
        match child {
            Some(child) => current = child,
            None => return current,
        }
    }
    current
}

/// Read a declaration name from its field, falling back to its first identifier child.
pub(super) fn declared_name(node: Node<'_>, bytes: &[u8]) -> String {
    node.child_by_field_name("name")
        .or_else(|| node.child_by_field_name("type"))
        .map(|name| normalize_line(&node_text(name, bytes)))
        .filter(|name| !name.is_empty())
        .or_else(|| {
            let fallback = first_kind_text(node, "identifier", bytes);
            (!fallback.is_empty()).then_some(fallback)
        })
        .unwrap_or_default()
}

/// Named children of a node, collected so the walk cursor can be released.
pub(super) fn children_vec(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
    children
}

/// First named child of a given kind, if the node has one.
pub(super) fn first_kind<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let children = children_vec(node);
    let found = children.into_iter().find(|child| child.kind() == kind);
    found
}

/// Normalized text of the first named child of a given kind.
pub(super) fn first_kind_text(node: Node<'_>, kind: &str, bytes: &[u8]) -> String {
    first_kind(node, kind)
        .map(|child| normalize_line(&node_text(child, bytes)))
        .unwrap_or_default()
}

/// Text of the first declared-type child of a node.
pub(super) fn type_child_text(node: Node<'_>, bytes: &[u8]) -> Option<String> {
    let children = children_vec(node);
    let found = children
        .into_iter()
        .find(|child| is_type_kind(child.kind()))
        .map(|child| normalize_line(&node_text(child, bytes)));
    found.filter(|text| !text.is_empty())
}

/// Whether a node kind represents a declared type in this grammar.
pub(super) fn is_type_kind(kind: &str) -> bool {
    TYPE_KINDS.contains(&kind)
}

/// Reduce a declared type to the bare name used as a key in the type index.
pub(super) fn bare_lookup(text: &str) -> String {
    let mut name = text.trim();
    if let Some(index) = name.find('<') {
        name = &name[..index];
    }
    if let Some(index) = name.rfind('.') {
        name = &name[index + 1..];
    }
    name.trim().to_owned()
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: Node<'_>, bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove the closing parenthesis and separator that trail a default expression.
pub(super) fn clean_default(text: &str) -> String {
    normalize_line(text)
        .trim_end_matches(')')
        .trim_end_matches(',')
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::*;

    /// A free function keeps its bare name, parameters and declared return type.
    #[test]
    fn discovers_free_function_with_signature_and_doc() {
        let source = "/** Echo returns its input.\n * @param text value to echo\n */\nfun echo(text: String): String = text";
        let found = discover(source, "Echo.kt");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "echo");
        assert_eq!(found[0].qualified_name, "echo");
        assert_eq!(found[0].kind, FnKind::Declaration);
        assert_eq!(found[0].class_name, None);
        assert_eq!(found[0].line, 4);
        assert_eq!(found[0].parameters.len(), 1);
        assert_eq!(found[0].parameters[0].name, "text");
        assert_eq!(found[0].parameters[0].type_, "String");
        assert_eq!(found[0].parameters[0].description, "value to echo");
        assert_eq!(found[0].returns.type_, "String");
        assert_eq!(
            found[0].doc_description.as_deref(),
            Some("Echo returns its input.")
        );
        assert!(found[0].source_code.starts_with("fun echo"));
    }

    /// Class members and companion methods use `Class.method` qualified names.
    #[test]
    fn discovers_class_and_companion_methods() {
        let source = r#"class Calculator(val factor: Int) {
    fun scale(value: Int): Int = value * factor
    companion object {
        fun of(value: Int): Calculator = Calculator(value)
    }
}
"#;
        let found = discover(source, "Calculator.kt");
        let names: Vec<&str> = found
            .iter()
            .map(|item| item.qualified_name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Calculator.<init>", "Calculator.scale", "Calculator.of"]
        );
        let scale = found.iter().find(|item| item.name == "scale").unwrap();
        assert_eq!(scale.kind, FnKind::Method);
        assert_eq!(scale.class_name.as_deref(), Some("Calculator"));
        let of = found.iter().find(|item| item.name == "of").unwrap();
        assert_eq!(of.class_name.as_deref(), Some("Calculator"));
        assert_eq!(of.qualified_name, "Calculator.of");
    }

    /// Defaults, `suspend` and nullable types are preserved in signatures.
    #[test]
    fn discovers_parameters_defaults_and_suspend() {
        let source = "suspend fun load(id: Int, tag: String? = null): String? = tag";
        let found = discover(source, "Load.kt");
        assert_eq!(found.len(), 1);
        assert!(found[0].is_async);
        assert_eq!(found[0].parameters.len(), 2);
        assert!(found[0].parameters[0].required);
        assert_eq!(found[0].parameters[1].name, "tag");
        assert_eq!(found[0].parameters[1].type_, "String?");
        assert_eq!(
            found[0].parameters[1].default_value,
            Some(Value::String("null".to_owned()))
        );
        assert!(!found[0].parameters[1].required);
        assert_eq!(found[0].returns.type_, "String?");
    }

    /// Classes, data-class constructor fields, objects and aliases enter the index.
    #[test]
    fn collects_types_from_classes_objects_and_aliases() {
        let source = r#"data class Item(val id: Int, val label: String)
object Registry { val name: String = "r" }
typealias ItemAlias = Item
"#;
        let types = collect_types(source);
        let item = types.get("Item").expect("data class must be indexed");
        assert_eq!(item.fields[0].name, "id");
        assert_eq!(item.fields[0].type_, "Int");
        assert_eq!(item.fields[1].name, "label");
        let registry = types.get("Registry").expect("object must be indexed");
        assert_eq!(registry.fields[0].name, "name");
        let alias = types.get("ItemAlias").expect("alias must be indexed");
        assert_eq!(alias.fields, item.fields);
    }

    /// A function declared inside another function's body is not discovered.
    #[test]
    fn ignores_nested_local_functions() {
        let source = "fun outer(): Int { fun inner(): Int = 1; return inner() }";
        let found = discover(source, "Nested.kt");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "outer");
    }

    /// A secondary constructor is recorded as an `<init>` method of its class.
    #[test]
    fn discovers_secondary_constructor() {
        let source = "class Box { constructor(value: Int) { println(value) } }";
        let found = discover(source, "Box.kt");
        assert!(found.iter().any(|item| item.qualified_name == "Box.<init>"));
        let init = found.iter().find(|item| item.name == "<init>").unwrap();
        assert_eq!(init.kind, FnKind::Method);
        assert_eq!(init.parameters.len(), 1);
        assert_eq!(init.returns.type_, "Box");
    }
}
