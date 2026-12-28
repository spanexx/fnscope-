use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::types::*;

/// Declarator wrappers that can sit between a definition and its name.
pub(super) const DECLARATOR_WRAPPERS: &[&str] = &[
    "pointer_declarator",
    "parenthesized_declarator",
    "attributed_declarator",
    "array_declarator",
];

/// Parse one C source file, or `None` when no tree can be produced.
pub(super) fn parse_tree(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = tree_sitter_c::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Discover every top-level function in one C file, sorted by `(line, name)`.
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
        if child.kind() == "function_definition" {
            record_c_fn(child, bytes, &types, &mut found);
        }
    }
    found.sort_by(|a, b| (a.line, &a.qualified_name).cmp(&(b.line, &b.qualified_name)));
    found.dedup_by(|a, b| a.qualified_name == b.qualified_name && a.line == b.line);
    found
}

/// Build one `DiscoveredFn` from a C `function_definition`.
pub(super) fn record_c_fn(
    node: Node<'_>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
    out: &mut Vec<DiscoveredFn>,
) {
    let declarator = match node
        .child_by_field_name("declarator")
        .and_then(find_function_declarator)
    {
        Some(declarator) => declarator,
        None => return,
    };
    let name = declarator
        .child_by_field_name("declarator")
        .map(|inner| bare_identifier(inner, bytes))
        .unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let doc = leading_c_comment(root_of(node), node.start_byte(), bytes)
        .map(|raw| parse_c_doc(&raw))
        .unwrap_or_default();
    let start = node.start_position();
    let end = node.end_position();

    out.push(DiscoveredFn {
        qualified_name: name.clone(),
        name,
        kind: FnKind::Declaration,
        line: start.row + 1,
        end_line: end.row + 1,
        source_code: node_text(node, bytes),
        parameters: extract_c_parameters(declarator, bytes, &doc),
        returns: extract_c_returns(node, declarator, bytes, types),
        doc_description: doc.description.clone(),
        tags: doc.tags.clone(),
        // C has no async keyword; a function is always a plain declaration.
        is_async: false,
        class_name: None,
    });
}

/// Descend declarator wrappers until the `function_declarator` carrying params.
pub(super) fn find_function_declarator(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node;
    loop {
        if current.kind() == "function_declarator" {
            return Some(current);
        }
        if !DECLARATOR_WRAPPERS.contains(&current.kind()) {
            return None;
        }
        current = current.child_by_field_name("declarator")?;
    }
}

/// Count pointer wrappers on the return declarator, e.g. `char *f()` has one.
pub(super) fn declarator_pointer_depth(mut node: Node<'_>) -> usize {
    let mut depth = 0usize;
    loop {
        match node.kind() {
            "pointer_declarator" => depth += 1,
            "parenthesized_declarator" | "attributed_declarator" | "array_declarator" => {}
            _ => break,
        }
        match node.child_by_field_name("declarator") {
            Some(inner) => node = inner,
            None => break,
        }
    }
    depth
}

/// First identifier under a declarator, ignoring nested type/qualifier nodes.
pub(super) fn bare_identifier(node: Node<'_>, bytes: &[u8]) -> String {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier"
    ) {
        return normalize_line(&node_text(node, bytes));
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let found = bare_identifier(child, bytes);
        if !found.is_empty() {
            return found;
        }
    }
    String::new()
}

/// Named parameters of a C `parameter_list`, in source order.
///
/// A bare `void` list and variadic `...` entries have no contract name and are
/// skipped. Pointer declarators contribute a `*` suffix to the declared type.
pub(super) fn extract_c_parameters(
    declarator: Node<'_>,
    bytes: &[u8],
    doc: &DocInfo,
) -> Vec<Parameter> {
    let mut params = Vec::new();
    let list = match declarator.child_by_field_name("parameters") {
        Some(list) => list,
        None => return params,
    };
    let mut cursor = list.walk();
    for declaration in list.named_children(&mut cursor) {
        if declaration.kind() != "parameter_declaration" {
            continue;
        }
        let inner = declaration.child_by_field_name("declarator");
        let name = inner
            .map(|node| bare_identifier(node, bytes))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let base = inner
            .map(|node| type_prefix(declaration, node, bytes))
            .unwrap_or_else(|| {
                declaration
                    .child_by_field_name("type")
                    .map(|node| normalize_line(&node_text(node, bytes)))
                    .unwrap_or_else(|| "unknown".to_owned())
            });
        let stars = inner.map(declarator_pointer_depth).unwrap_or(0);
        let type_ = if stars > 0 {
            format!("{base} {}", "*".repeat(stars))
        } else {
            base
        };
        params.push(Parameter {
            input_id: String::new(),
            description: doc
                .param_descriptions
                .get(&name)
                .cloned()
                .unwrap_or_default(),
            name,
            type_,
            required: true,
            default_value: None,
        });
    }
    params
}

/// Declared return type, with fields resolved through the shared type index.
pub(super) fn extract_c_returns(
    node: Node<'_>,
    declarator: Node<'_>,
    bytes: &[u8],
    types: &BTreeMap<String, ReturnShape>,
) -> ReturnShape {
    let base = type_prefix(node, declarator, bytes);
    if base.is_empty() {
        return ReturnShape::default();
    }
    let stars = declarator_pointer_depth(declarator);
    let type_ = if stars > 0 {
        format!("{base} {}", "*".repeat(stars))
    } else {
        base
    };
    let fields = resolve_fields_from_map(&c_type_lookup_name(&type_), types);
    ReturnShape { type_, fields }
}

/// Index named C structs, unions and typedefs for cross-file return fields.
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
    /// Walk the whole tree once so a type declared after its use still indexes.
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
            "struct_specifier" | "union_specifier" => self.record_specifier(node, bytes),
            "type_definition" => self.record_typedef(node, bytes),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child, bytes);
        }
    }

    pub(super) fn record_specifier(&mut self, node: Node<'_>, bytes: &[u8]) {
        let name = match node.child_by_field_name("name") {
            Some(name) => normalize_line(&node_text(name, bytes)),
            None => return,
        };
        if name.is_empty() {
            return;
        }
        let fields = self.fields_from_body(node, bytes);
        if !fields.is_empty() {
            self.named.insert(name, fields);
        }
    }

    /// Named members of a struct/union body, through the `field_declaration_list`.
    pub(super) fn fields_from_body(&self, node: Node<'_>, bytes: &[u8]) -> Vec<ReturnField> {
        let mut fields = Vec::new();
        let container = match node.child_by_field_name("body") {
            Some(body) => body,
            None => return fields,
        };
        let mut cursor = container.walk();
        for member in container.named_children(&mut cursor) {
            if member.kind() != "field_declaration" {
                continue;
            }
            let type_ = match member.child_by_field_name("type") {
                Some(node) => normalize_line(&node_text(node, bytes)),
                None => continue,
            };
            if type_.is_empty() {
                continue;
            }
            let mut declarators = member.walk();
            for declarator in member.children_by_field_name("declarator", &mut declarators) {
                let name = bare_identifier(declarator, bytes);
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

    /// A typedef indexes either the inline record body or its named target.
    pub(super) fn record_typedef(&mut self, node: Node<'_>, bytes: &[u8]) {
        let mut declarators = node.walk();
        let name = match node
            .children_by_field_name("declarator", &mut declarators)
            .next()
        {
            Some(declarator) => bare_identifier(declarator, bytes),
            None => return,
        };
        if name.is_empty() {
            return;
        }
        let target = match node.child_by_field_name("type") {
            Some(target) => target,
            None => return,
        };
        if matches!(target.kind(), "struct_specifier" | "union_specifier") {
            let fields = self.fields_from_body(target, bytes);
            if !fields.is_empty() {
                self.named.insert(name, fields);
                return;
            }
            if let Some(named) = target.child_by_field_name("name") {
                let named = normalize_line(&node_text(named, bytes));
                if !named.is_empty() {
                    self.aliases.insert(name, named);
                }
            }
            return;
        }
        let target_name = c_type_lookup_name(&normalize_line(&node_text(target, bytes)));
        if !target_name.is_empty() {
            self.aliases.insert(name, target_name);
        }
    }

    /// Resolve aliases after all declarations are indexed and drop empty entries.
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

/// Documentation facts read from the nearest contiguous leading comment.
#[derive(Default)]
pub(super) struct DocInfo {
    pub(super) description: Option<String>,
    pub(super) param_descriptions: HashMap<String, String>,
    pub(super) tags: Vec<String>,
}

/// Parse a C comment block into a description, `@param` texts and `@tags` values.
pub(super) fn parse_c_doc(raw: &str) -> DocInfo {
    let mut lines = Vec::new();
    let mut in_block = false;
    for line in raw.lines() {
        let mut line = line.trim();
        if line.starts_with("/*") {
            in_block = true;
        }
        let closes_block = line.ends_with("*/");
        for prefix in ["//", "/*", "*/", "*"] {
            if let Some(rest) = line.strip_prefix(prefix) {
                line = rest.trim();
            }
        }
        // A single-line `/* text */` keeps its closing delimiter after the
        // leading prefixes are removed; a block's last text line can too.
        if in_block {
            if let Some(rest) = line.strip_suffix("*/") {
                line = rest.trim();
            }
        }
        if closes_block {
            in_block = false;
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
