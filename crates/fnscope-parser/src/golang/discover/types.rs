use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Parse a Go comment block into a description, `@param` texts and `@tags` values.
pub(super) fn parse_go_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut line = line.trim();
        for prefix in ["//", "/*", "*/", "*"] {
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
            let name = words.next().unwrap_or_default().to_owned();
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

/// Combine the contiguous `//` comments immediately above a declaration.
pub(super) fn leading_go_comment(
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

/// Recursive half of [`leading_go_comment`]; only comments above the limit qualify.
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

/// Reduce a Go receiver or type name to the bare identifier used as an index key.
pub(super) fn bare_go_type(text: &str) -> String {
    let mut name = text.trim();
    while let Some(rest) = name.strip_prefix('*') {
        name = rest.trim_start();
    }
    if let Some(index) = name.find('[') {
        name = &name[..index];
    }
    if let Some(index) = name.rfind('.') {
        name = &name[index + 1..];
    }
    name.trim().to_string()
}

/// Normalize Go-only type prefixes before handing a name to the shared resolver.
pub(super) fn go_type_lookup_name(text: &str) -> String {
    let mut name = text.trim();
    loop {
        if let Some(rest) = name.strip_prefix('*') {
            name = rest.trim_start();
            continue;
        }
        if let Some(rest) = name.strip_prefix("[]") {
            name = rest.trim_start();
            continue;
        }
        break;
    }
    let bare = bare_go_type(name);
    if bare.is_empty() {
        name.trim().to_owned()
    } else {
        bare
    }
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

    /// A free function keeps its bare name, ordered parameters and single result.
    #[test]
    fn go_discovers_free_function_with_parameters_and_result() {
        let source = "// Echo returns its input.\nfunc Echo(text string) string { return text }";
        let found = discover(source, "echo.go");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Echo");
        assert_eq!(found[0].qualified_name, "Echo");
        assert_eq!(found[0].kind, FnKind::Declaration);
        assert_eq!(found[0].class_name, None);
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].parameters.len(), 1);
        assert_eq!(found[0].parameters[0].name, "text");
        assert_eq!(found[0].parameters[0].type_, "string");
        assert!(found[0].parameters[0].required);
        assert_eq!(found[0].returns.type_, "string");
        assert_eq!(
            found[0].doc_description.as_deref(),
            Some("Echo returns its input.")
        );
        assert!(found[0].source_code.starts_with("func Echo"));
    }

    /// A pointer receiver is stripped so the method is indexed by its type name.
    #[test]
    fn go_discovers_method_with_pointer_receiver() {
        let source = "type Service struct{}\nfunc (s *Service) Run(n int) int { return n }";
        let found = discover(source, "service.go");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Run");
        assert_eq!(found[0].qualified_name, "Service.Run");
        assert_eq!(found[0].kind, FnKind::Method);
        assert_eq!(found[0].class_name.as_deref(), Some("Service"));
        assert_eq!(found[0].parameters.len(), 1);
    }

    /// Grouped parameter names and named results are expanded in source order.
    #[test]
    fn go_expands_grouped_parameters_and_named_results() {
        let source = "func merge(a, b int) (total int, err error) { return a + b, nil }";
        let found = discover(source, "merge.go");
        assert_eq!(found.len(), 1);
        let names: Vec<&str> = found[0]
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        assert_eq!(names, ["a", "b"]);
        assert!(found[0]
            .parameters
            .iter()
            .all(|parameter| parameter.type_ == "int"));
        assert_eq!(found[0].returns.type_, "(int, error)");
        let fields: Vec<(&str, &str)> = found[0]
            .returns
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.type_.as_str()))
            .collect();
        assert_eq!(fields, [("total", "int"), ("err", "error")]);
    }

    /// Structs, interfaces and aliases form one BTreeMap-shaped type index.
    #[test]
    fn go_collect_types_indexes_struct_interface_and_alias() {
        let source = r#"package p
type Item struct { id int; label string }
type Reader interface { Read() (int, error) }
type Alias Item
"#;
        let types = collect_types(source);
        let item = types.get("Item").expect("struct must be indexed");
        assert_eq!(item.fields[0].name, "id");
        assert_eq!(item.fields[0].type_, "int");
        assert_eq!(item.fields[1].name, "label");
        let reader = types.get("Reader").expect("interface must be indexed");
        assert_eq!(reader.fields[0].name, "Read");
        assert_eq!(reader.fields[0].type_, "func() (int, error)");
        let alias = types.get("Alias").expect("alias must be indexed");
        assert_eq!(alias.fields, item.fields);
    }

    /// Function literals inside a body are not discovered as separate callables.
    #[test]
    fn go_ignores_nested_function_literals() {
        let source = "func outer() { inner := func() { }; _ = inner }";
        let found = discover(source, "nested.go");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "outer");
    }
}
