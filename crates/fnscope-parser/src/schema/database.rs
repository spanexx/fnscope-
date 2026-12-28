use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser};

use super::extraction::*;
use super::models::*;

/// `CREATE TABLE` statements with column fields and `REFERENCES` relation hints.
pub(super) fn sql_candidates(source: &str) -> Vec<SchemaCandidate> {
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
pub(super) fn sql_table(source: &str, start: usize) -> Option<(String, &str, usize)> {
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
pub(super) fn split_sql_commas(body: &str) -> Vec<&str> {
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
pub(super) fn sql_reference_target(part: &str) -> Option<String> {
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
pub(super) fn sql_foreign_key_columns(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    let start = lower.find("foreign key")? + "foreign key".len();
    let rest = part[start..].trim_start();
    let open = rest.find('(')?;
    let close = rest[open..].find(')')? + open;
    let columns = rest[open + 1..close].trim();
    (!columns.is_empty()).then(|| columns.to_owned())
}

/// Reads a `DEFAULT <value>` token, stopping before the next constraint keyword.
pub(super) fn sql_default(part: &str) -> Option<String> {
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
pub(super) fn normalize_sql_ident(value: &str) -> String {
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
    use super::super::*;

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
