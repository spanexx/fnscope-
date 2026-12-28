use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Combine the contiguous `//` or `/* */` comments above a declaration.
pub(super) fn leading_c_comment(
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

/// Recursive half of [`leading_c_comment`]; only comments above the limit qualify.
pub(super) fn collect_comments<'tree>(node: Node<'tree>, limit: usize, out: &mut Vec<Node<'tree>>) {
    if node.kind() == "comment" && node.end_byte() <= limit {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, limit, out);
    }
}

/// Walk up through wrappers so a documented declaration uses its own start byte.
pub(super) fn root_of(mut node: Node<'_>) -> Node<'_> {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}

/// Reduce a C return type to the bare name used as a key in the type index.
pub(super) fn c_type_lookup_name(type_: &str) -> String {
    let mut name = type_.trim();
    for prefix in ["struct ", "union ", "enum "] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest.trim_start();
            break;
        }
    }
    let name = name.trim_end_matches('*').trim();
    name.to_owned()
}

/// Declared type text before a declarator, keeping qualifiers but not storage.
pub(super) fn type_prefix(node: Node<'_>, declarator: Node<'_>, bytes: &[u8]) -> String {
    if declarator.start_byte() <= node.start_byte() {
        return normalize_line(&node_text(node, bytes));
    }
    let raw = String::from_utf8_lossy(&bytes[node.start_byte()..declarator.start_byte()]);
    let words = raw
        .split_whitespace()
        .filter(|word| {
            !matches!(
                *word,
                "static" | "extern" | "register" | "inline" | "auto" | "_Thread_local"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    words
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

    /// A top-level definition keeps its bare name, 1-based lines and doc text.
    #[test]
    fn c_discovers_top_level_function_with_doc() {
        let source = "/* add returns the sum of two values. */\nint add(int a, int b) {\n  return a + b;\n}\n";
        let found = discover(source, "add.c");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "add");
        assert_eq!(found[0].qualified_name, "add");
        assert_eq!(found[0].kind, FnKind::Declaration);
        assert_eq!(found[0].class_name, None);
        assert!(!found[0].is_async);
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].end_line, 4);
        assert_eq!(
            found[0].doc_description.as_deref(),
            Some("add returns the sum of two values.")
        );
        assert!(found[0].source_code.starts_with("int add("));
    }

    /// Named parameters, a pointer return and the bare `void` list are handled.
    #[test]
    fn c_extracts_parameters_and_return_type() {
        let source = r#"
// dup copies a string.
char *dup(const char *text, int count) {
  return 0;
}
int nothing(void) { return 0; }
"#;
        let found = discover(source, "dup.c");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "dup");
        assert_eq!(found[0].returns.type_, "char *");
        let names: Vec<&str> = found[0]
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        assert_eq!(names, ["text", "count"]);
        assert_eq!(found[0].parameters[0].type_, "const char *");
        assert_eq!(found[0].parameters[1].type_, "int");
        assert!(found[0].parameters.iter().all(|item| item.required));
        assert_eq!(found[1].name, "nothing");
        assert!(found[1].parameters.is_empty());
        assert_eq!(found[1].returns.type_, "int");
    }

    /// Structs, unions and typedefs index named fields through their wrappers.
    #[test]
    fn c_indexes_struct_union_and_typedef_fields() {
        let source = r#"
struct Point { int x; int y; };
union Value { int i; float f; };
typedef struct { int width; int height; } Size;
typedef struct Point Location;
"#;
        let types = collect_types(source);
        let point = types.get("Point").expect("struct must be indexed");
        assert_eq!(point.fields[0].name, "x");
        assert_eq!(point.fields[0].type_, "int");
        assert_eq!(point.fields[1].name, "y");
        let value = types.get("Value").expect("union must be indexed");
        assert_eq!(value.fields[0].name, "i");
        assert_eq!(value.fields[1].type_, "float");
        let size = types.get("Size").expect("typedef must be indexed");
        assert_eq!(size.fields[0].name, "width");
        assert_eq!(size.fields[1].name, "height");
        let location = types.get("Location").expect("alias must be indexed");
        assert_eq!(location.fields, point.fields);
    }

    /// Prototypes and nested definitions are not separate callables; same-file
    /// record fields resolve into a function's return shape during discovery.
    #[test]
    fn c_skips_prototypes_and_resolves_same_file_fields() {
        let source = r#"
typedef struct Point { int x; int y; } Point;
Point make(void);
Point make(void) { Point p; return p; }
"#;
        let found = discover(source, "make.c");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "make");
        assert_eq!(found[0].returns.type_, "Point");
        assert_eq!(found[0].returns.fields.len(), 2);
        assert_eq!(found[0].returns.fields[0].name, "x");
    }

    /// Multi-line block docs drop `*` decoration and the closing delimiter.
    #[test]
    fn c_parses_multiline_block_doc_without_delimiters() {
        let source = "/*\n * make builds a point.\n * @param x horizontal.\n * @tags geometry\n */\nPoint make(int x) { Point p; return p; }\n";
        let found = discover(source, "make.c");
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].doc_description.as_deref(),
            Some("make builds a point.")
        );
        assert_eq!(found[0].tags, ["geometry"]);
        assert_eq!(found[0].parameters[0].description, "horizontal.");
    }
}
