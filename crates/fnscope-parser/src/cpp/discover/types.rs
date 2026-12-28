use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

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
            "class_specifier" | "struct_specifier" => self.record_specifier(node, bytes),
            "type_definition" => self.record_type_definition(node, bytes),
            "alias_declaration" => self.record_using(node, bytes),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    pub(super) fn record_specifier(&mut self, node: Node<'_>, bytes: &[u8]) {
        let name = match specifier_name(node, bytes) {
            Some(name) => name,
            None => return,
        };
        let fields = self.fields_from_body(node, bytes);
        if !fields.is_empty() {
            self.named.insert(name, fields);
        }
    }

    /// Named fields of a `field_declaration_list`, skipping methods and functions.
    pub(super) fn fields_from_body(&self, node: Node<'_>, bytes: &[u8]) -> Vec<ReturnField> {
        let body = match node.child_by_field_name("body") {
            Some(body) if body.kind() == "field_declaration_list" => body,
            _ => return Vec::new(),
        };
        let mut fields = Vec::new();
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            if member.kind() != "field_declaration" || find_function_declarator(member).is_some() {
                continue;
            }
            let type_ = member
                .child_by_field_name("type")
                .map(|type_node| normalize_line(&node_text(type_node, bytes)))
                .unwrap_or_default();
            if type_.is_empty() {
                continue;
            }
            let mut declarators = member.walk();
            for declarator in member.children_by_field_name("declarator", &mut declarators) {
                for name in declarator_names(declarator, bytes) {
                    fields.push(ReturnField {
                        name,
                        type_: type_.clone(),
                    });
                }
            }
        }
        fields
    }

    pub(super) fn record_type_definition(&mut self, node: Node<'_>, bytes: &[u8]) {
        let mut declarators = node.walk();
        let alias = node
            .children_by_field_name("declarator", &mut declarators)
            .map(|declarator| bare_cpp_name(&node_text(declarator, bytes)))
            .find(|name| !name.is_empty());
        let alias = match alias {
            Some(alias) => alias,
            None => return,
        };
        if let Some(type_node) = node.child_by_field_name("type") {
            if matches!(type_node.kind(), "class_specifier" | "struct_specifier") {
                let fields = self.fields_from_body(type_node, bytes);
                if !fields.is_empty() {
                    self.named.insert(alias, fields);
                    return;
                }
            }
            self.aliases
                .insert(alias, cpp_type_lookup_name(&node_text(type_node, bytes)));
        }
    }

    pub(super) fn record_using(&mut self, node: Node<'_>, bytes: &[u8]) {
        let name = node
            .child_by_field_name("name")
            .map(|name| bare_cpp_name(&node_text(name, bytes)))
            .unwrap_or_default();
        let target = node
            .child_by_field_name("type")
            .map(|type_node| cpp_type_lookup_name(&node_text(type_node, bytes)))
            .unwrap_or_default();
        if !name.is_empty() && !target.is_empty() {
            self.aliases.insert(name, target);
        }
    }

    /// Resolve aliases to fields, then expose only named types with known fields.
    pub(super) fn named_map(&self) -> BTreeMap<String, ReturnShape> {
        let mut resolved = self.named.clone();
        for _ in 0..4 {
            let mut changed = false;
            for (alias, target) in &self.aliases {
                if !resolved.contains_key(alias) {
                    if let Some(fields) = resolved.get(target).cloned() {
                        resolved.insert(alias.clone(), fields);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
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

/// Recursively collect field names from one declarator, ignoring method declarators.
pub(super) fn declarator_names(node: Node<'_>, bytes: &[u8]) -> Vec<String> {
    if matches!(node.kind(), "field_identifier" | "identifier") {
        return vec![node_text(node, bytes).trim().to_owned()]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect();
    }
    if node.kind() == "function_declarator" {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        names.extend(declarator_names(child, bytes));
    }
    names
}

// ---------------------------------------------------------------------------
// Documentation and small helpers
// ---------------------------------------------------------------------------

/// Documentation facts read from the nearest contiguous leading `//` comment.
#[derive(Default)]
pub(super) struct DocInfo {
    pub(super) description: Option<String>,
    pub(super) param_descriptions: HashMap<String, String>,
    pub(super) tags: Vec<String>,
}

/// Parse a C++ comment block into a description, `@param` texts and `@tags` values.
pub(super) fn parse_cpp_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let line = line.trim().trim_start_matches("//").trim();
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
                .trim_end_matches(':')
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

/// Combine the contiguous `//` comments immediately above a declaration.
pub(super) fn leading_cpp_comment(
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
        let raw = node_text(comment, bytes);
        if !raw.trim_start().starts_with("//") {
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

/// Recursive half of [`leading_cpp_comment`]; only comments above the limit qualify.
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

/// Reduce a C++ name to its bare identifier for index lookups.
pub(super) fn bare_cpp_name(text: &str) -> String {
    cpp_type_lookup_name(text)
}

/// Reduce a declared C++ type to the bare name used as a key in the type index.
pub(crate) fn cpp_type_lookup_name(text: &str) -> String {
    let mut name = text.trim();
    for prefix in ["const ", "volatile ", "struct ", "class ", "typename "] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest.trim_start();
        }
    }
    name = name
        .trim_end_matches(|ch: char| ch == '*' || ch == '&' || ch == ' ')
        .trim();
    if let Some((_, last)) = name.rsplit_once("::") {
        name = last.trim();
    }
    if let Some(index) = name.find('<') {
        name = &name[..index];
    }
    name.trim().to_owned()
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(crate) fn node_text(node: Node<'_>, bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[node.start_byte()..node.end_byte()]).into_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(crate) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove surrounding quotes from a C++ string or character literal's source text.
pub(crate) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'"' | b'\'') && bytes[bytes.len() - 1] == bytes[0] {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::*;

    /// A free function keeps its bare name, ordered parameters and declared result.
    #[test]
    fn cpp_discovers_free_function_with_parameters_and_result() {
        let source = "// Add two values.\nint add(int a, int b) { return a + b; }";
        let found = discover(source, "add.cpp");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "add");
        assert_eq!(found[0].qualified_name, "add");
        assert_eq!(found[0].kind, FnKind::Declaration);
        assert_eq!(found[0].class_name, None);
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].returns.type_, "int");
        assert_eq!(found[0].doc_description.as_deref(), Some("Add two values."));
        assert!(found[0].source_code.starts_with("int add("));
    }

    /// Members are recorded as `Class.method`, including a constructor declaration.
    #[test]
    fn cpp_discovers_class_methods_and_constructor() {
        let source = r#"class Calc {
public:
  // Scale input.
  int scale(int n) { return n * 2; }
  Calc(int seed);
  void reset() const;
};
Calc::Calc(int seed) { (void)seed; }
"#;
        let found = discover(source, "calc.cpp");
        let names: Vec<&str> = found
            .iter()
            .map(|item| item.qualified_name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Calc.scale", "Calc.Calc", "Calc.reset", "Calc.Calc"]
        );
        assert!(found
            .iter()
            .all(|item| item.kind == FnKind::Method && item.class_name.as_deref() == Some("Calc")));
        let scale = found.iter().find(|item| item.name == "scale").unwrap();
        assert_eq!(scale.parameters.len(), 1);
        assert_eq!(scale.parameters[0].name, "n");
    }

    /// Optional defaults and a trailing return type are read from the declarator.
    #[test]
    fn cpp_reads_parameter_defaults_and_trailing_return() {
        let source = "auto combine(int a = 5, const char* b = \"x\") -> long { return a; }";
        let found = discover(source, "defaults.cpp");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].returns.type_, "long");
        assert_eq!(found[0].parameters.len(), 2);
        assert_eq!(found[0].parameters[0].name, "a");
        assert!(!found[0].parameters[0].required);
        assert_eq!(
            found[0].parameters[0].default_value,
            Some(Value::Number(5.into()))
        );
        assert_eq!(found[0].parameters[1].type_, "char");
        assert_eq!(
            found[0].parameters[1].default_value,
            Some(Value::String("x".to_owned()))
        );
    }

    /// Classes, structs, typedefs and using aliases form one type index.
    #[test]
    fn cpp_collect_types_indexes_fields_and_aliases() {
        let source = r#"struct Point { int x; double y; };
class Box { public: int width; };
typedef struct { int a; double b; } Pair;
using Alias = Point;
"#;
        let types = collect_types(source);
        let point = types.get("Point").expect("struct must be indexed");
        assert_eq!(point.fields[0].name, "x");
        assert_eq!(point.fields[0].type_, "int");
        assert_eq!(point.fields[1].name, "y");
        let box_ = types.get("Box").expect("class must be indexed");
        assert_eq!(box_.fields[0].name, "width");
        let pair = types.get("Pair").expect("typedef must be indexed");
        assert_eq!(pair.fields[0].name, "a");
        assert_eq!(pair.fields[1].type_, "double");
        let alias = types.get("Alias").expect("using alias must be indexed");
        assert_eq!(alias.fields, point.fields);
    }

    /// A method has no async flag and nested bodies never leak new callables.
    #[test]
    fn cpp_ignores_nested_function_bodies() {
        let source = "int outer() { auto inner = [](int x) { return x; }; return inner(1); }";
        let found = discover(source, "nested.cpp");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "outer");
        assert!(!found[0].is_async);
    }
}
