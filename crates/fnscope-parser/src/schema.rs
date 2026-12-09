//! Language-agnostic data-model extraction that runs beside function discovery.
//!
//! The scanner asks one entry point, [`extract_schemas`], for neutral candidates so the
//! graph builder never learns a grammar. TypeScript, Python, Go and Rust reuse the
//! tree-sitter grammars already compiled into this crate; Prisma and SQL use small text
//! scanners because those formats have no grammar here.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser};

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
const GENERATED_MARKER: &str = "fnscope:generated";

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
fn is_noise_path(relative_path: &str) -> bool {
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
fn file_name(relative_path: &str) -> &str {
    relative_path
        .rsplit_once('/')
        .map(|(_, name)| name)
        .unwrap_or(relative_path)
}

/// True when one of the first lines carries the generated marker behind a comment prefix.
fn has_generated_marker(source: &str) -> bool {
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
fn parse(language: tree_sitter::Language, source: &str) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

/// Exact source text of a node.
fn node_text(node: &Node<'_>, bytes: &[u8]) -> String {
    node.utf8_text(bytes).unwrap_or("").to_owned()
}

/// Adds a field once, comparing names case-insensitively.
fn push_field(fields: &mut Vec<SchemaFieldCandidate>, field: SchemaFieldCandidate) {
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
fn push_relation(relations: &mut Vec<SchemaRelationCandidate>, relation: SchemaRelationCandidate) {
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
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// TypeScript, TSX, JavaScript and JSX
// ---------------------------------------------------------------------------

/// Exported interfaces, object type aliases and classes with at least two members.
fn ts_candidates(source: &str) -> Vec<SchemaCandidate> {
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
fn ts_declaration(node: Node<'_>, bytes: &[u8]) -> Option<SchemaCandidate> {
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
fn ts_container_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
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
fn ts_class_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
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
fn ts_optional(node: Node<'_>, bytes: &[u8]) -> bool {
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
fn python_candidates(source: &str) -> Vec<SchemaCandidate> {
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
fn decorated_text(node: Node<'_>, bytes: &[u8]) -> String {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == "decorator")
        .map(|child| node_text(&child, bytes))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads one class when its bases/decorators mark it as a model.
fn python_class(node: Node<'_>, decorators: Option<&str>, bytes: &[u8]) -> Option<SchemaCandidate> {
    let name = node
        .child_by_field_name("name")
        .map(|name| node_text(&name, bytes))?;
    let bases = node
        .child_by_field_name("superclasses")
        .map(|value| node_text(&value, bytes))
        .unwrap_or_default();
    let decorated = decorators.unwrap_or("");
    let looks_like_model = decorated.to_ascii_lowercase().contains("dataclass")
        || ["BaseModel", "DeclarativeBase", "declarative_base", "Model"]
            .iter()
            .any(|base| bases.contains(base));
    if !looks_like_model {
        return None;
    }
    let body = node.child_by_field_name("body")?;
    let mut fields = Vec::new();
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        if member.kind() != "expression_statement" {
            continue;
        }
        let Some(assignment) = member.named_child(0) else {
            continue;
        };
        if assignment.kind() != "assignment" {
            continue;
        }
        let Some(left) = assignment.child_by_field_name("left") else {
            continue;
        };
        if left.kind() != "identifier" {
            continue;
        }
        let Some(type_node) = assignment.child_by_field_name("type") else {
            continue;
        };
        let field_name = node_text(&left, bytes).trim().to_owned();
        if field_name.starts_with('_') {
            continue;
        }
        let field_type = one_line(&node_text(&type_node, bytes));
        let optional =
            field_type.contains("Optional") || assignment.child_by_field_name("right").is_some();
        push_field(
            &mut fields,
            SchemaFieldCandidate {
                name: field_name,
                field_type,
                required: !optional,
                constraints: BTreeMap::new(),
            },
        );
    }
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

// ---------------------------------------------------------------------------
// Go
// ---------------------------------------------------------------------------

/// Exported Go structs with at least two exported fields.
fn go_candidates(source: &str) -> Vec<SchemaCandidate> {
    let language: tree_sitter::Language = tree_sitter_go::LANGUAGE.into();
    let Some(tree) = parse(language, source) else {
        return Vec::new();
    };
    let bytes = source.as_bytes();
    let root = tree.root_node();
    let mut candidates = Vec::new();
    let mut cursor = root.walk();
    for declaration in root.named_children(&mut cursor) {
        if declaration.kind() != "type_declaration" {
            continue;
        }
        let mut specs = declaration.walk();
        for spec in declaration.named_children(&mut specs) {
            if spec.kind() != "type_spec" {
                continue;
            }
            let Some(name) = spec.child_by_field_name("name") else {
                continue;
            };
            let name = node_text(&name, bytes).trim().to_owned();
            if !is_exported(&name) {
                continue;
            }
            let Some(target) = spec.child_by_field_name("type") else {
                continue;
            };
            if target.kind() != "struct_type" {
                continue;
            }
            let fields = go_struct_fields(target, bytes);
            if fields.len() < 2 {
                continue;
            }
            candidates.push(SchemaCandidate {
                name,
                source_file: String::new(),
                fields,
                relations: Vec::new(),
                origin: String::new(),
            });
        }
    }
    candidates
}

/// Exported fields of one Go struct, keeping grouped `a, b int` declarations.
fn go_struct_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
    let mut fields = Vec::new();
    let mut cursor = node.walk();
    let container = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "field_declaration_list")
        .unwrap_or(node);
    let mut members = container.walk();
    for member in container.named_children(&mut members) {
        if member.kind() != "field_declaration" {
            continue;
        }
        let field_type = member
            .child_by_field_name("type")
            .map(|value| one_line(&node_text(&value, bytes)))
            .unwrap_or_default();
        if field_type.is_empty() {
            continue;
        }
        let mut names = member.walk();
        for name in member.children_by_field_name("name", &mut names) {
            let name = node_text(&name, bytes).trim().to_owned();
            if !is_exported(&name) {
                continue;
            }
            push_field(
                &mut fields,
                SchemaFieldCandidate {
                    name,
                    field_type: field_type.clone(),
                    required: true,
                    constraints: BTreeMap::new(),
                },
            );
        }
    }
    fields
}

/// Go export rule: the first character is upper-case.
fn is_exported(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_uppercase())
}

// ---------------------------------------------------------------------------
// Rust
// ---------------------------------------------------------------------------

/// `pub struct` items with at least one public field and two named fields in total.
fn rust_candidates(source: &str) -> Vec<SchemaCandidate> {
    let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
    let Some(tree) = parse(language, source) else {
        return Vec::new();
    };
    let bytes = source.as_bytes();
    let root = tree.root_node();
    let mut candidates = Vec::new();
    let mut cursor = root.walk();
    for declaration in root.named_children(&mut cursor) {
        if declaration.kind() != "struct_item" || !has_pub_modifier(declaration) {
            continue;
        }
        let Some(name) = declaration.child_by_field_name("name") else {
            continue;
        };
        let Some(body) = declaration.child_by_field_name("body") else {
            continue;
        };
        let mut fields = Vec::new();
        let mut total = 0;
        let mut members = body.walk();
        for member in body.named_children(&mut members) {
            if member.kind() != "field_declaration" {
                continue;
            }
            total += 1;
            if !has_pub_modifier(member) {
                continue;
            }
            let (Some(field_name), Some(field_type)) = (
                member.child_by_field_name("name"),
                member.child_by_field_name("type"),
            ) else {
                continue;
            };
            let field_type = one_line(&node_text(&field_type, bytes));
            let required = !field_type.starts_with("Option<");
            push_field(
                &mut fields,
                SchemaFieldCandidate {
                    name: node_text(&field_name, bytes).trim().to_owned(),
                    field_type,
                    required,
                    constraints: BTreeMap::new(),
                },
            );
        }
        if total < 2 || fields.is_empty() {
            continue;
        }
        candidates.push(SchemaCandidate {
            name: node_text(&name, bytes).trim().to_owned(),
            source_file: String::new(),
            fields,
            relations: Vec::new(),
            origin: String::new(),
        });
    }
    candidates
}

/// True when a declaration carries a `pub` (or `pub(crate)`) modifier.
fn has_pub_modifier(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "visibility_modifier");
    found
}

// ---------------------------------------------------------------------------
// Prisma
// ---------------------------------------------------------------------------

/// `model Name { ... }` blocks in `schema.prisma`, including relation hints.
fn prisma_candidates(source: &str) -> Vec<SchemaCandidate> {
    let mut models: Vec<(String, Vec<String>)> = Vec::new();
    let mut current: Option<(String, Vec<String>)> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("model ") {
            let name = rest
                .split(|ch: char| ch.is_whitespace() || ch == '{')
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            if !name.is_empty() {
                current = Some((name, Vec::new()));
            }
            continue;
        }
        if trimmed == "}" {
            if let Some(model) = current.take() {
                models.push(model);
            }
            continue;
        }
        if let Some((_, lines)) = current.as_mut() {
            lines.push(trimmed.to_owned());
        }
    }
    if let Some(model) = current {
        models.push(model);
    }
    let model_names: BTreeSet<String> = models.iter().map(|(name, _)| name.clone()).collect();

    let mut candidates = Vec::new();
    for (name, lines) in models {
        let mut fields = Vec::new();
        let mut relations = Vec::new();
        for line in lines {
            if line.is_empty() || line.starts_with("//") || line.starts_with("@@") {
                continue;
            }
            let mut parts = line.split_whitespace();
            let Some(field_name) = parts.next() else {
                continue;
            };
            let Some(type_token) = parts.next() else {
                continue;
            };
            let base = type_token.trim_end_matches('?').trim_end_matches("[]");
            let mut constraints = BTreeMap::new();
            if line.contains("@id") {
                constraints.insert("id".to_owned(), serde_json::json!(true));
            }
            if line.contains("@unique") {
                constraints.insert("unique".to_owned(), serde_json::json!(true));
            }
            if let Some(default) = prisma_default(&line) {
                constraints.insert("default".to_owned(), serde_json::json!(default));
            }
            push_field(
                &mut fields,
                SchemaFieldCandidate {
                    name: field_name.to_owned(),
                    field_type: type_token.trim_end_matches('?').to_owned(),
                    required: !type_token.ends_with('?'),
                    constraints,
                },
            );
            if model_names.contains(base) {
                let kind = if type_token.ends_with("[]") {
                    "hasMany"
                } else {
                    "belongsTo"
                };
                let label = prisma_relation_label(&line).or_else(|| Some(field_name.to_owned()));
                push_relation(
                    &mut relations,
                    SchemaRelationCandidate {
                        target_name: base.to_owned(),
                        kind: kind.to_owned(),
                        label,
                    },
                );
            }
        }
        if fields.is_empty() {
            continue;
        }
        candidates.push(SchemaCandidate {
            name,
            source_file: String::new(),
            fields,
            relations,
            origin: String::new(),
        });
    }
    candidates
}

/// Reads a `@default(...)` argument as plain text.
fn prisma_default(line: &str) -> Option<String> {
    let start = line.find("@default(")? + "@default(".len();
    let rest = &line[start..];
    let end = rest.find(')').unwrap_or(rest.len());
    let value = rest[..end].trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Reads a `@relation("Name", ...)` label without treating `fields:` as one.
fn prisma_relation_label(line: &str) -> Option<String> {
    let start = line.find("@relation(")? + "@relation(".len();
    let rest = &line[start..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let end = rest[1..].find(quote)? + 1;
    let label = rest[1..end].trim();
    (!label.is_empty()).then(|| label.to_owned())
}

// ---------------------------------------------------------------------------
// SQL
// ---------------------------------------------------------------------------

/// `CREATE TABLE` statements with column fields and `REFERENCES` relation hints.
fn sql_candidates(source: &str) -> Vec<SchemaCandidate> {
    let lower = source.to_ascii_lowercase();
    let mut candidates = Vec::new();
    let mut search = 0;
    while let Some(offset) = lower[search..].find("create table") {
        let start = search + offset + "create table".len();
        let Some((name, body, next)) = sql_table(source, start) else {
            search = start;
            continue;
        };
        search = next;
        let mut fields = Vec::new();
        let mut relations = Vec::new();
        for part in split_sql_commas(body) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lowered = trimmed.to_ascii_lowercase();
            if lowered.starts_with("foreign key") || lowered.starts_with("constraint") {
                if let Some(target) = sql_reference_target(trimmed) {
                    push_relation(
                        &mut relations,
                        SchemaRelationCandidate {
                            target_name: target,
                            kind: "belongsTo".to_owned(),
                            label: sql_foreign_key_columns(trimmed),
                        },
                    );
                }
                continue;
            }
            if [
                "primary key",
                "unique",
                "check",
                "key ",
                "index ",
                "constraint",
            ]
            .iter()
            .any(|prefix| lowered.starts_with(prefix))
            {
                continue;
            }
            let mut tokens = trimmed.split_whitespace();
            let Some(column) = tokens.next() else {
                continue;
            };
            let column = normalize_sql_ident(column);
            let Some(type_token) = tokens.next() else {
                continue;
            };
            let mut constraints = BTreeMap::new();
            if lowered.contains("primary key") {
                constraints.insert("primaryKey".to_owned(), serde_json::json!(true));
            }
            if lowered.contains("unique") {
                constraints.insert("unique".to_owned(), serde_json::json!(true));
            }
            if let Some(default) = sql_default(trimmed) {
                constraints.insert("default".to_owned(), serde_json::json!(default));
            }
            push_field(
                &mut fields,
                SchemaFieldCandidate {
                    name: column.clone(),
                    field_type: type_token.trim_end_matches(',').to_owned(),
                    required: lowered.contains("not null"),
                    constraints,
                },
            );
            if let Some(target) = sql_reference_target(trimmed) {
                push_relation(
                    &mut relations,
                    SchemaRelationCandidate {
                        target_name: target,
                        kind: "belongsTo".to_owned(),
                        label: Some(column),
                    },
                );
            }
        }
        if fields.len() < 2 {
            continue;
        }
        candidates.push(SchemaCandidate {
            name,
            source_file: String::new(),
            fields,
            relations,
            origin: String::new(),
        });
    }
    candidates
}

/// Reads the table name and balanced body after `CREATE TABLE`.
fn sql_table(source: &str, start: usize) -> Option<(String, &str, usize)> {
    let rest = &source[start..];
    let open = rest.find('(')?;
    let mut name = rest[..open].trim().to_owned();
    for prefix in ["if not exists", "IF NOT EXISTS"] {
        if let Some(stripped) = name.to_ascii_lowercase().strip_prefix(prefix) {
            let offset = name.len() - stripped.len();
            name = name[offset..].trim().to_owned();
        }
    }
    let name = normalize_sql_ident(&name);
    if name.is_empty() {
        return None;
    }
    let body_start = start + open + 1;
    let bytes = source.as_bytes();
    let mut depth = 1;
    let mut quote: Option<u8> = None;
    let mut index = body_start;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if byte == active {
                quote = None;
            }
        } else {
            match byte {
                b'\'' | b'"' | b'`' => quote = Some(byte),
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((name, &source[body_start..index], index + 1));
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
    None
}

/// Splits a SQL definition list on commas outside parentheses and quotes.
fn split_sql_commas(body: &str) -> Vec<&str> {
    let bytes = body.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    let mut quote: Option<u8> = None;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if let Some(active) = quote {
            if byte == active {
                quote = None;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' | b'`' => quote = Some(byte),
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(&body[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts
}

/// Reads the table after `REFERENCES`, stripped of schema and quoting.
fn sql_reference_target(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    let offset = lower.find("references")? + "references".len();
    let rest = part[offset..].trim_start();
    let target = rest
        .split(|ch: char| ch.is_whitespace() || ch == '(')
        .next()
        .unwrap_or("");
    let target = normalize_sql_ident(target);
    (!target.is_empty()).then_some(target)
}

/// Column list from a table-level `FOREIGN KEY (a, b)` clause.
fn sql_foreign_key_columns(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    let start = lower.find("foreign key")? + "foreign key".len();
    let rest = part[start..].trim_start();
    let open = rest.find('(')?;
    let close = rest[open..].find(')')? + open;
    let columns = rest[open + 1..close].trim();
    (!columns.is_empty()).then(|| columns.to_owned())
}

/// Reads a `DEFAULT <value>` token, stopping before the next constraint keyword.
fn sql_default(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    let offset = lower.find("default")? + "default".len();
    let rest = part[offset..].trim_start();
    let value = rest
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .next()
        .unwrap_or("")
        .trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Strips quoting and a `schema.` prefix from a SQL identifier.
fn normalize_sql_ident(value: &str) -> String {
    let trimmed = value
        .trim()
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '`' | '[' | ']' | '(' | ')' | ';' | ','));
    trimmed
        .rsplit_once('.')
        .map(|(_, last)| last)
        .unwrap_or(trimmed)
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '`' | '[' | ']'))
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(candidates: &[SchemaCandidate]) -> Vec<&str> {
        candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect()
    }

    #[test]
    fn exported_typescript_interface_becomes_a_scanned_candidate() {
        let source = r#"
            interface Hidden { a: string; b: number }
            export interface User {
                id: string;
                email?: string;
                createdAt: Date;
            }
        "#;
        let found = extract_schemas("src/models/user.ts", "typescript", source);
        assert_eq!(names(&found), vec!["User"]);
        assert_eq!(found[0].origin, "scanned");
        assert_eq!(found[0].source_file, "src/models/user.ts");
        assert_eq!(found[0].fields.len(), 3);
        assert!(found[0].fields[0].required);
        assert!(!found[0].fields[1].required);
        assert_eq!(found[0].fields[2].field_type, "Date");
    }

    #[test]
    fn typescript_type_alias_and_class_need_two_members() {
        let source = r#"
            export type Wallet = { id: string; balance: number };
            export type Tiny = { id: string };
            export class Order {
                id: string;
                total: number;
                constructor() { this.id = ""; this.total = 0; }
            }
        "#;
        let found = extract_schemas("src/models.ts", "typescript", source);
        assert_eq!(names(&found), vec!["Wallet", "Order"]);
        assert_eq!(found[1].fields.len(), 2);
    }

    #[test]
    fn python_models_and_dataclasses_are_detected() {
        let source = r#"
class Helper:
    a: str
    b: str

class User(BaseModel):
    id: str
    email: Optional[str]
    name: str = "anon"

@dataclass
class Wallet:
    id: str
    balance: float
"#;
        let found = extract_schemas("app/models.py", "python", source);
        assert_eq!(names(&found), vec!["User", "Wallet"]);
        assert_eq!(found[0].fields.len(), 3);
        assert!(!found[0].fields[1].required);
        assert!(!found[0].fields[2].required);
    }

    #[test]
    fn go_exports_only_public_structs_with_two_public_fields() {
        let source = r#"
package models

type user struct { ID string; Email string }

type User struct {
    ID    string
    Email string
    age   int
}
"#;
        let found = extract_schemas("models/user.go", "go", source);
        assert_eq!(names(&found), vec!["User"]);
        assert_eq!(found[0].fields.len(), 2);
        assert_eq!(found[0].fields[0].field_type, "string");
    }

    #[test]
    fn rust_keeps_public_fields_of_a_public_struct() {
        let source = r#"
pub struct User {
    pub id: String,
    pub email: String,
    secret: String,
}

struct Hidden {
    pub id: String,
    pub email: String,
}
"#;
        let found = extract_schemas("src/models.rs", "rust", source);
        assert_eq!(names(&found), vec!["User"]);
        assert_eq!(found[0].fields.len(), 2);
    }

    #[test]
    fn prisma_models_keep_fields_and_relations() {
        let source = r#"
model User {
  id    String @id @default(uuid())
  email String @unique
  wallets Wallet[]
}

model Wallet {
  id      String @id
  balance Int
  owner   User @relation("Owner", fields: [ownerId], references: [id])
  ownerId String
}
"#;
        let found = extract_schemas("prisma/schema.prisma", "prisma", source);
        assert_eq!(names(&found), vec!["User", "Wallet"]);
        let wallet = &found[1];
        assert_eq!(wallet.fields[0].constraints["id"], serde_json::json!(true));
        assert_eq!(wallet.fields[1].field_type, "Int");
        assert!(wallet
            .relations
            .iter()
            .any(|relation| relation.target_name == "User"
                && relation.kind == "belongsTo"
                && relation.label.as_deref() == Some("Owner")));
        assert!(found[0]
            .relations
            .iter()
            .any(|relation| relation.target_name == "Wallet" && relation.kind == "hasMany"));
    }

    #[test]
    fn sql_create_table_keeps_columns_and_foreign_keys() {
        let source = r#"
CREATE TABLE users (
  id UUID PRIMARY KEY,
  email TEXT NOT NULL UNIQUE
);

create table if not exists orders (
  id integer primary key,
  user_id uuid not null,
  total numeric(10,2) default 0,
  FOREIGN KEY (user_id) REFERENCES users(id)
);
"#;
        let found = extract_schemas("db/schema.sql", "sql", source);
        assert_eq!(names(&found), vec!["users", "orders"]);
        let orders = &found[1];
        assert_eq!(orders.fields.len(), 3);
        assert!(orders.fields[1].required);
        assert_eq!(
            orders.fields[2].constraints["default"],
            serde_json::json!("0")
        );
        assert!(orders
            .relations
            .iter()
            .any(|relation| relation.target_name == "users"));
    }

    #[test]
    fn noise_paths_and_private_types_are_skipped() {
        let source = "export interface User { id: string; email: string }";
        assert!(extract_schemas("src/user.test.ts", "typescript", source).is_empty());
        assert!(extract_schemas("node_modules/pkg/user.ts", "typescript", source).is_empty());
        let single = "export interface Tiny { id: string }";
        assert!(extract_schemas("src/tiny.ts", "typescript", single).is_empty());
        assert!(extract_schemas("src/models.prisma", "prisma", "model A { id Int }").is_empty());
    }

    #[test]
    fn generated_marker_switches_origin_to_synced() {
        let source = "// fnscope:generated\n\nexport interface User { id: string; email: string }";
        let found = extract_schemas("src/generated/user.ts", "typescript", source);
        assert_eq!(found[0].origin, "synced");
    }
}
