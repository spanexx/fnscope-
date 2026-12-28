use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser};

use super::database::*;
use super::models::*;

/// One neutral field proposed by a scanner.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaFieldCandidate {
    /// Field name as written in the source.
    pub name: String,
    /// Freeform type text; never normalized to a language-neutral type.
    pub field_type: String,
    /// Whether the source marks the value as required.
    pub required: bool,
    /// Constraints read from annotations such as `@id`, `NOT NULL` or `@unique`.
    pub constraints: BTreeMap<String, serde_json::Value>,
}

/// One relation hint before target names are resolved to schema ids.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaRelationCandidate {
    /// Name of the schema or table the relation points at.
    pub target_name: String,
    /// Freeform relation kind such as `belongsTo` or `hasMany`.
    pub kind: String,
    /// Optional display label, usually the owning field or relation name.
    pub label: Option<String>,
}

/// One data model found in a source file, before ids are assigned.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaCandidate {
    /// Declared model/type/table name.
    pub name: String,
    /// Relative source path the model came from.
    pub source_file: String,
    /// Fields in source order.
    pub fields: Vec<SchemaFieldCandidate>,
    /// Relations whose targets are resolved once every candidate is known.
    pub relations: Vec<SchemaRelationCandidate>,
    /// `scanned` normally, or `synced` for files carrying the generated marker.
    pub origin: String,
}

/// Marker written into generated files; a candidate from such a file is `synced`.
pub(super) const GENERATED_MARKER: &str = "fnscope:generated";

/// Extracts schema candidates from one source file.
///
/// `language_id` is the adapter id (or `prisma`/`sql` for the text formats). Unknown
/// languages and noise paths return an empty list rather than guessing.
pub fn extract_schemas(
    relative_path: &str,
    language_id: &str,
    source: &str,
) -> Vec<SchemaCandidate> {
    if is_noise_path(relative_path) {
        return Vec::new();
    }
    let language = language_id.trim().to_ascii_lowercase();
    let mut candidates = match language.as_str() {
        "typescript" | "tsx" | "javascript" | "jsx" | "ts" | "js" => ts_candidates(source),
        "python" | "py" => python_candidates(source),
        "go" => go_candidates(source),
        "rust" | "rs" => rust_candidates(source),
        "prisma" => {
            if file_name(relative_path) == "schema.prisma" {
                prisma_candidates(source)
            } else {
                Vec::new()
            }
        }
        "sql" => sql_candidates(source),
        _ => Vec::new(),
    };
    let origin = if has_generated_marker(source) {
        "synced"
    } else {
        "scanned"
    };
    candidates.retain(|candidate| !candidate.fields.is_empty());
    for candidate in &mut candidates {
        candidate.source_file = relative_path.to_owned();
        candidate.origin = origin.to_owned();
    }
    candidates
}

/// Test/spec and dependency paths never populate the Data Model canvas.
pub(super) fn is_noise_path(relative_path: &str) -> bool {
    let path = relative_path.replace('\\', "/").to_ascii_lowercase();
    if path
        .split('/')
        .any(|component| component.starts_with('.') && !component.is_empty())
    {
        return true;
    }
    for component in path.split('/') {
        if matches!(
            component,
            "node_modules" | "dist" | "target" | "__pycache__" | "vendor"
        ) {
            return true;
        }
    }
    let name = file_name(&path);
    name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with("_test.go")
        || name.ends_with("_test.py")
        || name.starts_with("test_")
        || path.starts_with("tests/")
        || path.starts_with("test/")
        || path.starts_with("spec/")
        || path.contains("/tests/")
        || path.contains("/test/")
        || path.contains("/spec/")
}

/// Last path component, lower-cased by the caller when needed.
pub(super) fn file_name(relative_path: &str) -> &str {
    relative_path
        .rsplit_once('/')
        .map(|(_, name)| name)
        .unwrap_or(relative_path)
}

/// True when one of the first lines carries the generated marker behind a comment prefix.
pub(super) fn has_generated_marker(source: &str) -> bool {
    source.lines().take(5).any(|line| {
        let mut text = line.trim();
        for prefix in ["//", "--", "#", "/*", "*"] {
            if let Some(rest) = text.strip_prefix(prefix) {
                text = rest.trim();
                break;
            }
        }
        text.starts_with(GENERATED_MARKER)
    })
}

/// Parses with the grammar selected by `language`, or `None` when unavailable.
pub(super) fn parse(language: tree_sitter::Language, source: &str) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Exact source text of a node.
pub(super) fn node_text(node: &Node<'_>, bytes: &[u8]) -> String {
    node.utf8_text(bytes).unwrap_or("").to_owned()
}

/// Adds a field once, comparing names case-insensitively.
pub(super) fn push_field(fields: &mut Vec<SchemaFieldCandidate>, field: SchemaFieldCandidate) {
    if field.name.is_empty()
        || fields
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(&field.name))
    {
        return;
    }
    fields.push(field);
}

/// Adds a relation once, comparing `(target, kind, label)`.
pub(super) fn push_relation(
    relations: &mut Vec<SchemaRelationCandidate>,
    relation: SchemaRelationCandidate,
) {
    if relation.target_name.is_empty()
        || relations.iter().any(|existing| {
            existing
                .target_name
                .eq_ignore_ascii_case(&relation.target_name)
                && existing.kind == relation.kind
                && existing.label == relation.label
        })
    {
        return;
    }
    relations.push(relation);
}

/// Collapses whitespace so a type read from a multi-line node stays one line.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// TypeScript, TSX, JavaScript and JSX
// ---------------------------------------------------------------------------

/// Exported interfaces, object type aliases and classes with at least two members.
pub(super) fn ts_candidates(source: &str) -> Vec<SchemaCandidate> {
    let language: tree_sitter::Language = tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into();
    let Some(tree) = parse(language, source) else {
        return Vec::new();
    };
    let bytes = source.as_bytes();
    let root = tree.root_node();
    let mut candidates = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        if child.kind() == "export_statement" {
            let mut inner = child.walk();
            for declaration in child.named_children(&mut inner) {
                if let Some(candidate) = ts_declaration(declaration, bytes) {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates
}

/// Reads one exported declaration into a candidate when it carries at least two members.
pub(super) fn ts_declaration(node: Node<'_>, bytes: &[u8]) -> Option<SchemaCandidate> {
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, bytes))?;
    let fields = match node.kind() {
        "interface_declaration" => node
            .child_by_field_name("body")
            .map(|body| ts_container_fields(body, bytes))
            .unwrap_or_default(),
        "type_alias_declaration" => node
            .child_by_field_name("value")
            .filter(|value| value.kind() == "object_type")
            .map(|value| ts_container_fields(value, bytes))
            .unwrap_or_default(),
        "class_declaration" | "abstract_class_declaration" => node
            .child_by_field_name("body")
            .map(|body| ts_class_fields(body, bytes))
            .unwrap_or_default(),
        _ => return None,
    };
    if fields.len() < 2 {
        return None;
    }
    Some(SchemaCandidate {
        name: name.trim().to_owned(),
        source_file: String::new(),
        fields,
        relations: Vec::new(),
        origin: String::new(),
    })
}

/// Property signatures of an interface or object type.
pub(super) fn ts_container_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
    let mut fields = Vec::new();
    let mut cursor = node.walk();
    for member in node.named_children(&mut cursor) {
        if member.kind() != "property_signature" {
            continue;
        }
        let Some(name) = member.child_by_field_name("name") else {
            continue;
        };
        let field_type = member
            .child_by_field_name("type")
            .map(|value| one_line(&node_text(&value, bytes)))
            .map(|value| value.trim_start_matches(':').trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "unknown".to_owned());
        let required = !ts_optional(member, bytes);
        push_field(
            &mut fields,
            SchemaFieldCandidate {
                name: node_text(&name, bytes).trim().to_owned(),
                field_type,
                required,
                constraints: BTreeMap::new(),
            },
        );
    }
    fields
}

/// Declared class properties (methods and constructors are ignored).
pub(super) fn ts_class_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
    let mut fields = Vec::new();
    let mut cursor = node.walk();
    for member in node.named_children(&mut cursor) {
        if !matches!(
            member.kind(),
            "public_field_definition" | "property_definition" | "field_definition"
        ) {
            continue;
        }
        let Some(name) = member.child_by_field_name("name") else {
            continue;
        };
        let field_type = member
            .child_by_field_name("type")
            .map(|value| one_line(&node_text(&value, bytes)))
            .map(|value| value.trim_start_matches(':').trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "unknown".to_owned());
        let required = !ts_optional(member, bytes);
        push_field(
            &mut fields,
            SchemaFieldCandidate {
                name: node_text(&name, bytes).trim().to_owned(),
                field_type,
                required,
                constraints: BTreeMap::new(),
            },
        );
    }
    fields
}

/// Reads the optional `?` marker without confusing it with a conditional type.
pub(super) fn ts_optional(node: Node<'_>, bytes: &[u8]) -> bool {
    let mut cursor = node.walk();
    if node.children(&mut cursor).any(|child| child.kind() == "?") {
        return true;
    }
    node_text(&node, bytes)
        .split(':')
        .next()
        .is_some_and(|head| head.contains('?'))
}

// ---------------------------------------------------------------------------
// Python
// ---------------------------------------------------------------------------

/// Pydantic/SQLAlchemy/dataclass classes with at least two annotated fields.
pub(super) fn python_candidates(source: &str) -> Vec<SchemaCandidate> {
    let language: tree_sitter::Language = tree_sitter_python::LANGUAGE.into();
    let Some(tree) = parse(language, source) else {
        return Vec::new();
    };
    let bytes = source.as_bytes();
    let root = tree.root_node();
    let mut candidates = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "class_definition" => {
                if let Some(candidate) = python_class(child, None, bytes) {
                    candidates.push(candidate);
                }
            }
            "decorated_definition" => {
                let decorators = decorated_text(child, bytes);
                let mut inner = child.walk();
                for declaration in child.named_children(&mut inner) {
                    if declaration.kind() == "class_definition" {
                        if let Some(candidate) = python_class(declaration, Some(&decorators), bytes)
                        {
                            candidates.push(candidate);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    candidates
}

/// Concatenated decorator text used to detect `@dataclass`.
pub(super) fn decorated_text(node: Node<'_>, bytes: &[u8]) -> String {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == "decorator")
        .map(|child| node_text(&child, bytes))
        .collect::<Vec<_>>()
        .join(" ")
}
