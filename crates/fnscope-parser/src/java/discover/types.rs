use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Combine contiguous `line_comment` (`//`) nodes immediately above a declaration.
pub(super) fn leading_line_comment(
    root: Node<'_>,
    declaration_start: usize,
    bytes: &[u8],
) -> Option<String> {
    let mut comments = Vec::new();
    collect_line_comments(root, declaration_start, &mut comments);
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

/// Recursive half of [`leading_line_comment`]; only comments above the limit qualify.
pub(super) fn collect_line_comments<'tree>(
    node: Node<'tree>,
    limit: usize,
    out: &mut Vec<Node<'tree>>,
) {
    if node.kind() == "line_comment" && node.end_byte() <= limit {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_line_comments(child, limit, out);
    }
}

/// Walk up through wrappers so a documented declaration uses its own start byte.
pub(super) fn root_of(mut node: Node<'_>) -> Node<'_> {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: Node<'_>, bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::*;

    /// A class method is qualified by its class and keeps its doc comment.
    #[test]
    fn java_discovers_class_method_with_doc_and_kind() {
        let source = r#"
public class Service {
    // normalize trims the supplied text.
    public String normalize(String text) { return text.trim(); }
}
"#;
        let found = discover(source, "Service.java");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "normalize");
        assert_eq!(found[0].qualified_name, "Service.normalize");
        assert_eq!(found[0].kind, FnKind::Method);
        assert_eq!(found[0].class_name.as_deref(), Some("Service"));
        assert_eq!(
            found[0].doc_description.as_deref(),
            Some("normalize trims the supplied text.")
        );
        assert!(found[0].source_code.starts_with("public String normalize"));
    }

    /// A constructor is a method-shaped callable returning `void`.
    #[test]
    fn java_discovers_constructor_as_method() {
        let source = "class Box {\n  Box(int size) { this.size = size; }\n  int size;\n}";
        let found = discover(source, "Box.java");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Box");
        assert_eq!(found[0].qualified_name, "Box.Box");
        assert_eq!(found[0].kind, FnKind::Method);
        assert_eq!(found[0].class_name.as_deref(), Some("Box"));
        assert_eq!(found[0].returns.type_, "void");
        assert_eq!(found[0].parameters.len(), 1);
        assert_eq!(found[0].parameters[0].type_, "int");
    }

    /// Formal parameters, varargs and the declared return type are preserved.
    #[test]
    fn java_discovers_parameters_and_return_type() {
        let source = r#"
class Api {
    java.util.List<String> load(String key, String... rest) { return null; }
}
"#;
        let found = discover(source, "Api.java");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].parameters.len(), 2);
        assert_eq!(found[0].parameters[0].name, "key");
        assert_eq!(found[0].parameters[0].type_, "String");
        assert_eq!(found[0].parameters[1].name, "rest");
        assert_eq!(found[0].parameters[1].type_, "String");
        assert_eq!(found[0].returns.type_, "java.util.List<String>");
    }

    /// Interface method signatures are callables even without a body.
    #[test]
    fn java_discovers_interface_method_signature() {
        let source = "interface Reader {\n  // Read one item.\n  String read(int id);\n}";
        let found = discover(source, "Reader.java");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].qualified_name, "Reader.read");
        assert_eq!(found[0].kind, FnKind::Method);
        assert_eq!(found[0].doc_description.as_deref(), Some("Read one item."));
    }

    /// Local classes and their methods inside a body are not discovered.
    #[test]
    fn java_ignores_local_classes_inside_method_bodies() {
        let source = r#"
class Outer {
    void run() {
        class Inner { void hidden() {} }
        Inner local = new Inner();
    }
}
"#;
        let found = discover(source, "Outer.java");
        let names: Vec<&str> = found
            .iter()
            .map(|item| item.qualified_name.as_str())
            .collect();
        assert_eq!(names, ["Outer.run"]);
    }

    /// Class fields and record components form one BTreeMap-shaped type index.
    #[test]
    fn java_collect_types_indexes_class_fields_and_record_components() {
        let source = r#"
class RoleResult { String role; int score; }
record Pair(String left, int right) {}
"#;
        let types = collect_types(source);
        let result = types.get("RoleResult").expect("class must be indexed");
        assert_eq!(result.fields[0].name, "role");
        assert_eq!(result.fields[0].type_, "String");
        assert_eq!(result.fields[1].name, "score");
        let pair = types.get("Pair").expect("record must be indexed");
        assert_eq!(pair.fields[0].name, "left");
        assert_eq!(pair.fields[0].type_, "String");
        assert_eq!(pair.fields[1].name, "right");
    }

    /// Same-file return fields resolve during discovery; cross-file ones do not.
    #[test]
    fn java_resolves_same_file_return_fields_only() {
        let source = r#"
class Item { String id; }
class Repo { Item load() { return null; } }
"#;
        let found = discover(source, "Repo.java");
        let load = found
            .iter()
            .find(|item| item.name == "load")
            .expect("load must be discovered");
        assert_eq!(load.returns.type_, "Item");
        assert_eq!(load.returns.fields.len(), 1);
        assert_eq!(load.returns.fields[0].name, "id");

        let other = discover("class Repo { Item load() { return null; } }", "Other.java");
        assert!(other[0].returns.fields.is_empty());
    }
}
