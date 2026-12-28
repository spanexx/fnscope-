use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser};

use super::database::*;
use super::extraction::*;

/// Reads one class when its bases/decorators mark it as a model.
pub(super) fn python_class(
    node: Node<'_>,
    decorators: Option<&str>,
    bytes: &[u8],
) -> Option<SchemaCandidate> {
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
pub(super) fn go_candidates(source: &str) -> Vec<SchemaCandidate> {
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
pub(super) fn go_struct_fields(node: Node<'_>, bytes: &[u8]) -> Vec<SchemaFieldCandidate> {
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
pub(super) fn is_exported(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_uppercase())
}

// ---------------------------------------------------------------------------
// Rust
// ---------------------------------------------------------------------------

/// `pub struct` items with at least one public field and two named fields in total.
pub(super) fn rust_candidates(source: &str) -> Vec<SchemaCandidate> {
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
pub(super) fn has_pub_modifier(node: Node<'_>) -> bool {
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
pub(super) fn prisma_candidates(source: &str) -> Vec<SchemaCandidate> {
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
pub(super) fn prisma_default(line: &str) -> Option<String> {
    let start = line.find("@default(")? + "@default(".len();
    let rest = &line[start..];
    let end = rest.find(')').unwrap_or(rest.len());
    let value = rest[..end].trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Reads a `@relation("Name", ...)` label without treating `fields:` as one.
pub(super) fn prisma_relation_label(line: &str) -> Option<String> {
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
