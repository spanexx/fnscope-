//! Path-safe, framework-aware source generation for the blueprint.
//!
//! The planner and the apply step share one renderer, so a dry run and a real
//! write can never disagree about a file's bytes. Only slug-built relative paths
//! reach [`safe_join`], which canonicalizes the deepest existing ancestor so a
//! symlinked directory cannot escape the project root.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, Context, Result};
use fnscope_model::{
    DraftFnRecord, GeneratePlan, GeneratedFile, GeneratedLink, ProjectBlueprint, SchemaRecord,
};

/// Everything the planner needs; borrowed so the server can pass a snapshot.
pub struct GenerateInput<'a> {
    /// Project root; every generated path resolves inside it.
    pub root: &'a Path,
    /// Intended stack, absent for a project that has no blueprint row.
    pub blueprint: Option<&'a ProjectBlueprint>,
    /// Schemas that become the shared model file.
    pub schemas: &'a [SchemaRecord],
    /// Drafts that become one function file each.
    pub drafts: &'a [DraftFnRecord],
    /// Allow replacing an existing target without the generated marker.
    pub overwrite: bool,
}

/// One rendered file plus the draft links it contributes.
struct RenderedFile {
    /// Project-relative forward-slash path.
    path: String,
    /// Complete file body including the ownership marker.
    content: String,
    /// Continuity links when this file represents one or more drafts.
    links: Vec<GeneratedLink>,
}

/// Supported template families; unknown languages use the neutral fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stack {
    TypeScript,
    Python,
    Rust,
    Go,
    Other,
}

/// Maps a freeform blueprint language onto the template family.
fn stack_for(language: &str) -> Stack {
    match language.trim().to_ascii_lowercase().as_str() {
        "typescript" | "ts" | "javascript" | "js" => Stack::TypeScript,
        "python" | "py" => Stack::Python,
        "rust" => Stack::Rust,
        "go" | "golang" => Stack::Go,
        _ => Stack::Other,
    }
}

/// Whether codegen has a real template for this language.
///
/// Unknown languages fall back to comment-only stubs, which look generated but
/// still need a full manual rewrite; callers that write files refuse instead.
pub fn language_is_supported(language: &str) -> bool {
    stack_for(language) != Stack::Other
}

/// File extension for the neutral fallback, derived from the freeform language.
fn fallback_ext(language: &str) -> &'static str {
    match language.trim().to_ascii_lowercase().as_str() {
        "java" => "java",
        "kotlin" | "kt" => "kt",
        "c" => "c",
        "cpp" | "c++" => "cpp",
        "csharp" | "c#" | "cs" => "cs",
        "ruby" | "rb" => "rb",
        "php" => "php",
        "swift" => "swift",
        "sql" => "sql",
        _ => "txt",
    }
}

/// Language-appropriate marker prefix.
fn marker(stack: Stack) -> &'static str {
    match stack {
        Stack::Python => "# fnscope:generated",
        _ => "// fnscope:generated",
    }
}

/// Comment prefix for a template family.
fn comment(stack: Stack) -> &'static str {
    match stack {
        Stack::Python => "#",
        _ => "//",
    }
}

/// Reports whether an existing body carries the generated marker.
fn has_marker(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim() == "// fnscope:generated" || line.trim() == "# fnscope:generated")
}

/// Lowercases and reduces a freeform name to `[a-z0-9-]`.
///
/// Camel-case boundaries become word breaks so `createUser` maps to `create-user`
/// instead of an unreadable `createuser`, while underscores and spaces split too.
fn slug(value: &str) -> Option<String> {
    let out = words(value).join("-");
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Splits a freeform name into lowercase words, including camelCase boundaries.
fn words(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && previous_lower && !current.is_empty() {
                out.push(current.to_ascii_lowercase());
                current.clear();
            }
            current.push(ch);
            previous_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else if !current.is_empty() {
            out.push(current.to_ascii_lowercase());
            current.clear();
            previous_lower = false;
        }
    }
    if !current.is_empty() {
        out.push(current.to_ascii_lowercase());
    }
    out
}

/// PascalCase identifier with a deterministic fallback.
fn pascal(value: &str) -> String {
    let mut out = String::new();
    for word in words(value) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "Draft".to_owned()
    } else if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("N{out}")
    } else {
        out
    }
}

/// camelCase identifier with a deterministic fallback.
fn camel(value: &str) -> String {
    let pascal = pascal(value);
    let mut chars = pascal.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
        None => "draft".to_owned(),
    }
}

/// snake_case identifier with a deterministic fallback.
fn snake(value: &str) -> String {
    let out = words(value).join("_");
    if out.is_empty() {
        "draft".to_owned()
    } else if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("n_{out}")
    } else {
        out
    }
}

/// Keeps only identifier characters, used for object keys and parameters.
fn ident(value: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_owned();
    if out.is_empty() {
        fallback.to_owned()
    } else if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("_{out}")
    } else {
        out
    }
}

/// Reports whether text is already a plain identifier.
fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {
            chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        }
        _ => false,
    }
}

/// TypeScript type for a neutral type text.
fn ts_type(value: &str) -> String {
    let text = value.trim();
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "" | "unknown" | "any" => "unknown".to_owned(),
        "string" | "text" | "email" | "uuid" | "url" | "datetime" | "date" | "time"
        | "timestamp" | "password" => "string".to_owned(),
        "integer" | "int" | "number" | "float" | "double" | "decimal" | "money" | "bigint" => {
            "number".to_owned()
        }
        "boolean" | "bool" => "boolean".to_owned(),
        "array" | "list" | "string[]" => "string[]".to_owned(),
        "object" | "json" | "dict" | "record" => "Record<string, unknown>".to_owned(),
        _ if text.ends_with("[]") => format!("{}[]", ts_type(&text[..text.len() - 1])),
        _ if is_identifier(text) => pascal(text),
        _ => "unknown".to_owned(),
    }
}

/// Python annotation for a neutral type text.
fn py_type(value: &str) -> String {
    let text = value.trim();
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "" | "unknown" | "any" | "object" => "object".to_owned(),
        "string" | "text" | "email" | "uuid" | "url" | "datetime" | "date" | "time"
        | "timestamp" | "password" => "str".to_owned(),
        "integer" | "int" | "bigint" => "int".to_owned(),
        "number" | "float" | "double" | "decimal" | "money" => "float".to_owned(),
        "boolean" | "bool" => "bool".to_owned(),
        "array" | "list" | "string[]" => "list".to_owned(),
        "json" | "dict" | "record" => "dict".to_owned(),
        _ if is_identifier(text) => pascal(text),
        _ => "object".to_owned(),
    }
}

/// Rust type for a neutral type text.
fn rust_type(value: &str) -> String {
    let text = value.trim();
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "" | "unknown" | "any" | "string" | "text" | "email" | "uuid" | "url" | "datetime"
        | "date" | "time" | "timestamp" | "password" => "String".to_owned(),
        "integer" | "int" | "bigint" => "i64".to_owned(),
        "number" | "float" | "double" | "decimal" | "money" => "f64".to_owned(),
        "boolean" | "bool" => "bool".to_owned(),
        "array" | "list" | "string[]" => "Vec<String>".to_owned(),
        "object" | "json" | "dict" | "record" => {
            "std::collections::BTreeMap<String, String>".to_owned()
        }
        _ if is_identifier(text) => pascal(text),
        _ => "String".to_owned(),
    }
}

/// Go type for a neutral type text.
fn go_type(value: &str) -> String {
    let text = value.trim();
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "" | "unknown" | "any" | "string" | "text" | "email" | "uuid" | "url" | "datetime"
        | "date" | "time" | "timestamp" | "password" => "string".to_owned(),
        "integer" | "int" | "bigint" => "int64".to_owned(),
        "number" | "float" | "double" | "decimal" | "money" => "float64".to_owned(),
        "boolean" | "bool" => "bool".to_owned(),
        "array" | "list" | "string[]" => "[]string".to_owned(),
        "object" | "json" | "dict" | "record" => "map[string]any".to_owned(),
        _ if is_identifier(text) => pascal(text),
        _ => "any".to_owned(),
    }
}

/// Prisma scalar type for a neutral type text.
fn prisma_type(value: &str) -> String {
    let text = value.trim();
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "integer" | "int" => "Int".to_owned(),
        "bigint" => "BigInt".to_owned(),
        "number" | "float" | "double" | "money" => "Float".to_owned(),
        "decimal" => "Decimal".to_owned(),
        "boolean" | "bool" => "Bool".to_owned(),
        "datetime" | "date" | "time" | "timestamp" => "DateTime".to_owned(),
        "json" | "object" | "dict" | "record" => "Json".to_owned(),
        "array" | "list" => "String[]".to_owned(),
        _ => "String".to_owned(),
    }
}

/// Deterministic function symbol for a draft inside its file.
fn draft_symbol(stack: Stack, draft: &DraftFnRecord) -> String {
    let base = if draft.name.trim().is_empty() {
        draft.id.as_str()
    } else {
        draft.name.as_str()
    };
    match stack {
        Stack::TypeScript => camel(base),
        Stack::Python | Stack::Rust => snake(base),
        Stack::Go => pascal(base),
        Stack::Other => snake(base),
    }
}

/// Project-relative path of the shared schema file for one stack.
fn schema_path(stack: Stack, database: Option<&str>) -> String {
    match stack {
        Stack::TypeScript => {
            if database
                .map(|value| value.trim().to_ascii_lowercase())
                .as_deref()
                == Some("prisma")
            {
                "prisma/schema.prisma".to_owned()
            } else {
                "src/models.ts".to_owned()
            }
        }
        Stack::Python => "app/models.py".to_owned(),
        Stack::Rust => "src/generated/models.rs".to_owned(),
        Stack::Go => "internal/models/models.go".to_owned(),
        Stack::Other => format!("models.{}", fallback_ext("")),
    }
}

/// Extracts the source lines that differ, capped at the contract's preview size.
fn preview_diff(existing: Option<&str>, rendered: &str) -> String {
    const MAX_LINES: usize = 20;
    let old_lines: Vec<&str> = existing
        .map(|text| text.lines().collect())
        .unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for (index, line) in rendered.lines().enumerate() {
        let same = existing.is_some() && old_lines.get(index) == Some(&line);
        if same {
            continue;
        }
        out.push(format!("+ {line}"));
        if out.len() == MAX_LINES {
            out.push("...".to_owned());
            break;
        }
    }
    if out.is_empty() && existing.is_some() {
        out.push("~ content changed".to_owned());
    }
    out.join("\n")
}

/// Joins a relative generated path onto the root and refuses any escape.
///
/// Absolute paths and `..` components are rejected outright. The deepest existing
/// ancestor is canonicalized and must stay under the canonical root, which blocks a
/// symlinked directory from redirecting a write outside the project.
pub fn safe_join(root: &Path, rel: &Path) -> Result<PathBuf> {
    if rel.is_absolute() {
        bail!("generated path must be relative: {}", rel.display());
    }
    for component in rel.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            other => bail!(
                "generated path {:?} may not contain {other:?}",
                rel.display().to_string()
            ),
        }
    }
    let root_canon = root
        .canonicalize()
        .with_context(|| format!("project root {} is not readable", root.display()))?;
    let target = root.join(rel);
    let mut ancestor = target.as_path();
    loop {
        match ancestor.canonicalize() {
            Ok(canonical) => {
                if !canonical.starts_with(&root_canon) {
                    bail!(
                        "generated path {:?} escapes the project root",
                        rel.display().to_string()
                    );
                }
                return Ok(target);
            }
            Err(_) => {
                ancestor = ancestor.parent().ok_or_else(|| {
                    anyhow::anyhow!(
                        "generated path {:?} has no existing ancestor",
                        rel.display().to_string()
                    )
                })?;
            }
        }
    }
}

/// Renders the shared schema file for one stack.
fn render_schema(stack: Stack, schemas: &[SchemaRecord]) -> String {
    let prefix = comment(stack);
    let mut out = String::new();
    out.push_str(marker(stack));
    out.push('\n');
    if schemas.is_empty() {
        out.push_str(&format!("{prefix} no schemas authored yet\n"));
        if stack == Stack::Go {
            out.push_str("package models\n");
        }
        return out;
    }
    out.push('\n');
    match stack {
        Stack::TypeScript => {
            for schema in schemas {
                out.push_str(&format!("export interface {} {{\n", pascal(&schema.name)));
                for field in &schema.fields {
                    let name = ident(&field.name, "field");
                    let optional = if field.required { "" } else { "?" };
                    out.push_str(&format!(
                        "  {name}{optional}: {};\n",
                        ts_type(&field.field_type)
                    ));
                }
                for relation in &schema.relations {
                    let label = relation.label.as_deref().unwrap_or("");
                    out.push_str(&format!(
                        "  // relation: {} -> {} {label}\n",
                        relation.kind, relation.target_schema_id
                    ));
                }
                out.push_str("}\n\n");
            }
        }
        Stack::Python => {
            for schema in schemas {
                out.push_str(&format!("class {}:\n", pascal(&schema.name)));
                if schema.fields.is_empty() {
                    out.push_str("    pass\n");
                }
                for field in &schema.fields {
                    out.push_str(&format!(
                        "    {}: {}\n",
                        snake(&field.name),
                        py_type(&field.field_type)
                    ));
                }
                for relation in &schema.relations {
                    let label = relation.label.as_deref().unwrap_or("");
                    out.push_str(&format!(
                        "    # relation: {} -> {} {label}\n",
                        relation.kind, relation.target_schema_id
                    ));
                }
                out.push('\n');
            }
        }
        Stack::Rust => {
            for schema in schemas {
                out.push_str(&format!("pub struct {} {{\n", pascal(&schema.name)));
                for field in &schema.fields {
                    out.push_str(&format!(
                        "    pub {}: {},\n",
                        snake(&field.name),
                        rust_type(&field.field_type)
                    ));
                }
                for relation in &schema.relations {
                    let label = relation.label.as_deref().unwrap_or("");
                    out.push_str(&format!(
                        "    // relation: {} -> {} {label}\n",
                        relation.kind, relation.target_schema_id
                    ));
                }
                out.push_str("}\n\n");
            }
        }
        Stack::Go => {
            out.push_str("package models\n\n");
            for schema in schemas {
                out.push_str(&format!("type {} struct {{\n", pascal(&schema.name)));
                for field in &schema.fields {
                    out.push_str(&format!(
                        "    {} {}\n",
                        pascal(&field.name),
                        go_type(&field.field_type)
                    ));
                }
                for relation in &schema.relations {
                    let label = relation.label.as_deref().unwrap_or("");
                    out.push_str(&format!(
                        "    // relation: {} -> {} {label}\n",
                        relation.kind, relation.target_schema_id
                    ));
                }
                out.push_str("}\n\n");
            }
        }
        Stack::Other => {
            for schema in schemas {
                out.push_str(&format!("{prefix} schema {}\n", schema.name));
                for field in &schema.fields {
                    out.push_str(&format!(
                        "{prefix} field {}: {}\n",
                        field.name, field.field_type
                    ));
                }
                for relation in &schema.relations {
                    out.push_str(&format!(
                        "{prefix} relation {} -> {}\n",
                        relation.kind, relation.target_schema_id
                    ));
                }
            }
        }
    }
    out
}

/// Renders the Prisma schema, whose marker is a `//` comment.
fn render_prisma(schemas: &[SchemaRecord]) -> String {
    let mut out = String::new();
    out.push_str("// fnscope:generated\n");
    if schemas.is_empty() {
        out.push_str("// no schemas authored yet\n");
        return out;
    }
    out.push('\n');
    for schema in schemas {
        out.push_str(&format!("model {} {{\n", pascal(&schema.name)));
        for field in &schema.fields {
            let name = ident(&field.name, "field");
            let scalar = prisma_type(&field.field_type);
            let optional = if field.required { "" } else { "?" };
            out.push_str(&format!("  {name} {scalar}{optional}\n"));
        }
        for relation in &schema.relations {
            let label = relation.label.as_deref().unwrap_or("");
            out.push_str(&format!(
                "  // relation: {} -> {} {label}\n",
                relation.kind, relation.target_schema_id
            ));
        }
        out.push_str("}\n\n");
    }
    out
}

/// Emits a step body with one indentation prefix per line.
fn emit_code(out: &mut String, code: &str, indent: &str) {
    for line in code.lines() {
        out.push_str(indent);
        out.push_str(line);
        out.push('\n');
    }
}

/// Renders one draft block without the shared module header.
fn render_draft_block(
    stack: Stack,
    draft: &DraftFnRecord,
    symbol: &str,
    emit_package: bool,
) -> String {
    let prefix = comment(stack);
    let has_body = draft.steps.iter().any(|step| !step.code.trim().is_empty());
    let mut out = String::new();
    out.push_str(&format!("{prefix} fnscope:fn={}\n", draft.id));
    if let Some(description) = draft
        .description
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        out.push_str(&format!("{prefix} {description}\n"));
    }
    out.push('\n');
    match stack {
        Stack::TypeScript => {
            let pascal = pascal(&draft.name);
            out.push_str(&format!("export interface {pascal}Input {{\n"));
            for input in &draft.inputs {
                let name = ident(&input.name, "input");
                let optional = if input.required { "" } else { "?" };
                out.push_str(&format!(
                    "  {name}{optional}: {};\n",
                    ts_type(&input.field_type)
                ));
            }
            out.push_str("}\n\n");
            let returns = if draft.returns.trim().is_empty() {
                "void".to_owned()
            } else {
                ts_type(&draft.returns)
            };
            out.push_str(&format!(
                "export function {symbol}(input: {pascal}Input): {returns} {{\n"
            ));
            for step in &draft.steps {
                out.push_str(&format!(
                    "  // fnscope:step={} {}\n",
                    step.id,
                    one_line(&step.title)
                ));
                if !step.code.trim().is_empty() {
                    emit_code(&mut out, &step.code, "  ");
                }
            }
            for error in &draft.errors {
                out.push_str(&format!("  // fnscope:error={}\n", one_line(error)));
            }
            if !has_body {
                if returns == "void" {
                    out.push_str("  return;\n");
                } else {
                    out.push_str(&format!("  return undefined as unknown as {returns};\n"));
                }
            }
            out.push_str("}\n");
        }
        Stack::Python => {
            let returns = if draft.returns.trim().is_empty() {
                "None".to_owned()
            } else {
                py_type(&draft.returns)
            };
            out.push_str(&format!("def {symbol}(input: dict) -> {returns}:\n"));
            if let Some(description) = draft
                .description
                .as_deref()
                .filter(|text| !text.trim().is_empty())
            {
                out.push_str(&format!("    \"\"\"{}.\"\"\"\n", one_line(description)));
            }
            for step in &draft.steps {
                out.push_str(&format!(
                    "    # fnscope:step={} {}\n",
                    step.id,
                    one_line(&step.title)
                ));
                if !step.code.trim().is_empty() {
                    emit_code(&mut out, &step.code, "    ");
                }
            }
            for error in &draft.errors {
                out.push_str(&format!("    # fnscope:error={}\n", one_line(error)));
            }
            if !has_body {
                out.push_str(&format!(
                    "    raise NotImplementedError(\"fnscope: generated {symbol}\")\n"
                ));
            }
        }
        Stack::Rust => {
            let params: Vec<String> = draft
                .inputs
                .iter()
                .map(|input| format!("{}: {}", snake(&input.name), rust_type(&input.field_type)))
                .collect();
            let returns = if draft.returns.trim().is_empty() {
                "()".to_owned()
            } else {
                rust_type(&draft.returns)
            };
            out.push_str(&format!(
                "pub fn {symbol}({}) -> {returns} {{\n",
                params.join(", ")
            ));
            for step in &draft.steps {
                out.push_str(&format!(
                    "    // fnscope:step={} {}\n",
                    step.id,
                    one_line(&step.title)
                ));
                if !step.code.trim().is_empty() {
                    emit_code(&mut out, &step.code, "    ");
                }
            }
            if !has_body {
                out.push_str(&format!("    todo!(\"fnscope: generated {symbol}\")\n"));
            }
            out.push_str("}\n");
        }
        Stack::Go => {
            if emit_package {
                let package = draft
                    .module
                    .as_deref()
                    .and_then(slug)
                    .map(|module| module.replace('-', "_"))
                    .filter(|module| is_identifier(module))
                    .unwrap_or_else(|| "core".to_owned());
                out.push_str(&format!("package {package}\n\n"));
            }
            let params: Vec<String> = draft
                .inputs
                .iter()
                .map(|input| {
                    format!(
                        "{} {}",
                        ident(&input.name, "Input"),
                        go_type(&input.field_type)
                    )
                })
                .collect();
            let returns = if draft.returns.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", go_type(&draft.returns))
            };
            out.push_str(&format!(
                "func {symbol}({}){returns} {{\n",
                params.join(", ")
            ));
            for step in &draft.steps {
                out.push_str(&format!(
                    "    // fnscope:step={} {}\n",
                    step.id,
                    one_line(&step.title)
                ));
                if !step.code.trim().is_empty() {
                    emit_code(&mut out, &step.code, "    ");
                }
            }
            if !has_body {
                out.push_str(&format!("    panic!(\"fnscope: generated {symbol}\")\n"));
            }
            out.push_str("}\n");
        }
        Stack::Other => {
            out.push_str(&format!("{prefix} draft {}\n", draft.name));
            out.push_str(&format!("{prefix} fn {symbol}\n"));
            for input in &draft.inputs {
                out.push_str(&format!(
                    "{prefix} input {}: {}\n",
                    input.name, input.field_type
                ));
            }
            for step in &draft.steps {
                out.push_str(&format!(
                    "{prefix} fnscope:step={} {}\n",
                    step.id,
                    one_line(&step.title)
                ));
            }
        }
    }
    out
}

/// Renders one single-draft file for one stack (kept for unit tests and callers).
#[cfg(test)]
fn render_draft(stack: Stack, draft: &DraftFnRecord, symbol: &str) -> String {
    let mut out = String::new();
    out.push_str(marker(stack));
    out.push('\n');
    out.push_str(&render_draft_block(stack, draft, symbol, true));
    out
}

/// Renders one module file containing every draft assigned to it.
fn render_draft_module(stack: Stack, entries: &[(&DraftFnRecord, String)]) -> String {
    let mut out = String::new();
    out.push_str(marker(stack));
    out.push('\n');
    for (index, (draft, symbol)) in entries.iter().enumerate() {
        out.push('\n');
        out.push_str(&render_draft_block(stack, draft, symbol, index == 0));
    }
    out
}

/// Collapses a step or error line so it stays inside one comment.
fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Renders every planned file in draft order; the apply step reuses this exactly.
fn render_files(input: &GenerateInput<'_>) -> Result<Vec<RenderedFile>> {
    let language = input
        .blueprint
        .map(|blueprint| blueprint.language.trim().to_owned())
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| "text".to_owned());
    let stack = stack_for(&language);
    let database = input
        .blueprint
        .and_then(|blueprint| blueprint.database.as_deref());
    let prisma = stack == Stack::TypeScript
        && database
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref()
            == Some("prisma");

    let mut out = Vec::new();
    let schema_rel = if prisma {
        "prisma/schema.prisma".to_owned()
    } else if stack == Stack::Other {
        format!("models.{}", fallback_ext(&language))
    } else {
        schema_path(stack, database)
    };
    let schema_content = if prisma {
        render_prisma(input.schemas)
    } else {
        render_schema(stack, input.schemas)
    };
    // An empty blueprint generates nothing: no schema file without schemas.
    if !input.schemas.is_empty() {
        out.push(RenderedFile {
            path: schema_rel,
            content: schema_content,
            links: Vec::new(),
        });
    }

    let mut used: HashSet<String> = out.iter().map(|file| file.path.clone()).collect();
    let ext = match stack {
        Stack::TypeScript => "ts",
        Stack::Python => "py",
        Stack::Rust => "rs",
        Stack::Go => "go",
        Stack::Other => fallback_ext(&language),
    };
    let module_counts = {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for draft in input.drafts {
            let key = draft
                .module
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            if let Some(key) = key {
                *counts.entry(key).or_insert(0) += 1;
            }
        }
        counts
    };

    // Group drafts that share one module file so every export stays in the same file.
    let mut groups: Vec<(String, Vec<(&DraftFnRecord, String)>)> = Vec::new();
    for draft in input.drafts {
        let symbol = draft_symbol(stack, draft);
        let module = draft
            .module
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let base = slug(draft.name.as_str())
            .or_else(|| slug(draft.id.as_str()))
            .unwrap_or_else(|| "draft".to_owned());
        let path = if let Some(module) = module {
            let normalized = module.replace('\\', "/");
            let trimmed = normalized.trim_start_matches("./");
            let has_extension = Path::new(trimmed).extension().is_some();
            let path_like = trimmed.contains('/') || has_extension;
            if path_like {
                if has_extension {
                    trimmed.to_owned()
                } else {
                    format!("{trimmed}.{ext}")
                }
            } else if module_counts.get(module).copied().unwrap_or(0) > 1 {
                let slugged = slug(module).unwrap_or_else(|| "core".to_owned());
                match stack {
                    Stack::TypeScript => format!("src/{slugged}.ts"),
                    Stack::Python => format!("app/{slugged}.py"),
                    Stack::Rust => format!("src/generated/{slugged}.rs"),
                    Stack::Go => format!("internal/{slugged}/{slugged}.go"),
                    Stack::Other => format!("{slugged}.{ext}"),
                }
            } else {
                let slugged = slug(module).unwrap_or_else(|| "core".to_owned());
                match stack {
                    Stack::TypeScript => format!("src/{slugged}/{base}.ts"),
                    Stack::Python => format!("app/{slugged}/{base}.py"),
                    Stack::Rust => format!("src/generated/{slugged}/{base}.rs"),
                    Stack::Go => format!("internal/{slugged}/{base}.go"),
                    Stack::Other => format!("{slugged}/{base}.{ext}"),
                }
            }
        } else {
            let slugged = "core";
            match stack {
                Stack::TypeScript => format!("src/{slugged}/{base}.ts"),
                Stack::Python => format!("app/{slugged}/{base}.py"),
                Stack::Rust => format!("src/generated/{slugged}/{base}.rs"),
                Stack::Go => format!("internal/{slugged}/{base}.go"),
                Stack::Other => format!("{slugged}/{base}.{ext}"),
            }
        };
        if let Some((_, entries)) = groups.iter_mut().find(|(group, _)| *group == path) {
            entries.push((draft, symbol));
            continue;
        }
        let mut unique = path;
        if used.contains(&unique) {
            let stem = unique
                .rsplit_once('.')
                .map(|(stem, suffix)| format!("{stem}-2.{suffix}"))
                .unwrap_or_else(|| format!("{unique}-2"));
            unique = stem;
        }
        used.insert(unique.clone());
        groups.push((unique, vec![(draft, symbol)]));
    }

    for (path, entries) in groups {
        let content = render_draft_module(stack, &entries);
        let links = entries
            .iter()
            .map(|(draft, symbol)| GeneratedLink {
                fn_id: draft.id.clone(),
                file: path.clone(),
                symbol: symbol.clone(),
            })
            .collect();
        out.push(RenderedFile {
            path,
            content,
            links,
        });
    }
    Ok(out)
}

/// Plans every file without touching disk; dry-run and apply share this plan.
pub fn plan_generation(input: &GenerateInput<'_>) -> Result<GeneratePlan> {
    let rendered = render_files(input)?;
    let language = input
        .blueprint
        .map(|blueprint| blueprint.language.trim().to_owned())
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| "text".to_owned());
    let framework = input
        .blueprint
        .and_then(|blueprint| blueprint.framework.clone());
    let database = input
        .blueprint
        .and_then(|blueprint| blueprint.database.clone());

    let mut files = Vec::with_capacity(rendered.len());
    let mut links = Vec::new();
    for file in &rendered {
        let target = safe_join(input.root, Path::new(&file.path))?;
        let existing = match std::fs::read_to_string(&target) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(error).with_context(|| format!("reading existing file {}", file.path))
            }
        };
        let generated = existing.as_deref().map(has_marker).unwrap_or(false);
        let action = match existing.as_deref() {
            None => "created",
            Some(text) if text == file.content && has_marker(text) => "unchanged",
            Some(text) if has_marker(text) || input.overwrite => "updated",
            Some(_) => "blocked",
        };
        let diff = if action == "unchanged" {
            String::new()
        } else {
            preview_diff(existing.as_deref(), &file.content)
        };
        files.push(GeneratedFile {
            path: file.path.clone(),
            action: action.to_owned(),
            bytes: file.content.len(),
            diff,
            generated,
        });
        for link in &file.links {
            links.push(link.clone());
        }
    }

    let created = files.iter().filter(|file| file.action == "created").count();
    let updated = files.iter().filter(|file| file.action == "updated").count();
    let unchanged = files
        .iter()
        .filter(|file| file.action == "unchanged")
        .count();
    let blocked = files.iter().filter(|file| file.action == "blocked").count();
    Ok(GeneratePlan {
        files,
        links,
        language,
        framework,
        database,
        created,
        updated,
        unchanged,
        blocked,
        applied: false,
    })
}

/// Writes created/updated files atomically inside `input.root`; skips blocked.
pub fn apply_generation(input: &GenerateInput<'_>, plan: &GeneratePlan) -> Result<()> {
    let rendered = render_files(input)?;
    for planned in &plan.files {
        if planned.action != "created" && planned.action != "updated" {
            continue;
        }
        let file = rendered
            .iter()
            .find(|file| file.path == planned.path)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "plan path {:?} is not produced by the current blueprint",
                    planned.path
                )
            })?;
        write_atomic(input.root, &file.path, &file.content)?;
    }
    Ok(())
}

/// Counter for temp file names that never collide inside one process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Creates parent directories under the root, then writes through temp plus rename.
fn write_atomic(root: &Path, rel: &str, content: &str) -> Result<()> {
    // Verify before creating anything; the deepest existing ancestor must be inside root.
    let target = safe_join(root, Path::new(rel))?;
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("generated path {rel:?} has no parent directory"))?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("creating parent for generated file {rel}"))?;
    // Re-check after creation: a symlink must never redirect the write outside root.
    let root_canon = root
        .canonicalize()
        .with_context(|| format!("project root {} is not readable", root.display()))?;
    let parent_canon = parent
        .canonicalize()
        .with_context(|| format!("parent for generated file {rel} is not readable"))?;
    if !parent_canon.starts_with(&root_canon) {
        bail!("generated path {rel:?} escapes the project root");
    }
    let target = safe_join(root, Path::new(rel))?;

    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".fnscope-tmp-{}-{counter}", std::process::id()));
    std::fs::write(&temp, content).with_context(|| format!("writing temporary file for {rel}"))?;
    match std::fs::rename(&temp, &target) {
        Ok(()) => Ok(()),
        Err(error) => {
            // Windows refuses to rename over an existing file; replace it explicitly.
            if target.exists() {
                std::fs::remove_file(&target)
                    .with_context(|| format!("replacing generated file {rel}"))?;
                std::fs::rename(&temp, &target)
                    .with_context(|| format!("renaming generated file {rel}"))?;
                Ok(())
            } else {
                let _ = std::fs::remove_file(&temp);
                Err(error).with_context(|| format!("renaming generated file {rel}"))
            }
        }
    }
}

/// Project-relative path of the schema file, exposed for tests and callers.
pub fn schema_file_path(input: &GenerateInput<'_>) -> String {
    let language = input
        .blueprint
        .map(|blueprint| blueprint.language.trim().to_owned())
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| "text".to_owned());
    let stack = stack_for(&language);
    let database = input
        .blueprint
        .and_then(|blueprint| blueprint.database.as_deref());
    if stack == Stack::TypeScript
        && database
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref()
            == Some("prisma")
    {
        "prisma/schema.prisma".to_owned()
    } else if stack == Stack::Other {
        format!("models.{}", fallback_ext(&language))
    } else {
        schema_path(stack, database)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{DraftFnInput, DraftFnStep, SchemaField, SchemaRelation};

    /// Temp project directory removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "fnscope-codegen-{tag}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("temp root");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn blueprint(language: &str, database: Option<&str>) -> ProjectBlueprint {
        ProjectBlueprint {
            name: "demo".to_owned(),
            language: language.to_owned(),
            framework: None,
            database: database.map(str::to_owned),
            notes: None,
        }
    }

    fn schema() -> SchemaRecord {
        SchemaRecord {
            id: "sch_user".to_owned(),
            name: "User".to_owned(),
            description: None,
            fields: vec![
                SchemaField {
                    id: "fld_id".to_owned(),
                    name: "id".to_owned(),
                    field_type: "uuid".to_owned(),
                    required: true,
                    constraints: Default::default(),
                },
                SchemaField {
                    id: "fld_email".to_owned(),
                    name: "email".to_owned(),
                    field_type: "string".to_owned(),
                    required: true,
                    constraints: Default::default(),
                },
            ],
            relations: Vec::new(),
            origin: "authored".to_owned(),
            source_file: None,
        }
    }

    fn draft() -> DraftFnRecord {
        DraftFnRecord {
            id: "fn_create_user".to_owned(),
            kind: "function".to_owned(),
            name: "createUser".to_owned(),
            module: Some("Accounts".to_owned()),
            description: Some("Create one user".to_owned()),
            inputs: vec![DraftFnInput {
                id: "in_email".to_owned(),
                name: "email".to_owned(),
                field_type: "string".to_owned(),
                required: true,
                default: None,
            }],
            steps: vec![DraftFnStep {
                id: "step_1".to_owned(),
                title: "Normalize the email".to_owned(),
                detail: String::new(),
                ..Default::default()
            }],
            returns: "User".to_owned(),
            errors: vec!["invalid email".to_owned()],
            edges: Vec::new(),
        }
    }

    #[test]
    fn only_the_four_template_stacks_are_reported_supported() {
        for language in [
            "TypeScript",
            "ts",
            "JavaScript",
            "Python",
            "Rust",
            "Go",
            "golang",
        ] {
            assert!(language_is_supported(language), "{language}");
        }
        for language in ["", "text", "Java", "Kotlin", "SQL"] {
            assert!(!language_is_supported(language), "{language}");
        }
    }

    #[test]
    fn draft_step_code_replaces_the_placeholder_body() {
        let mut draft = draft();
        draft.steps[0].code = "return { id: input.email } as User;".to_owned();
        let text = render_draft(Stack::TypeScript, &draft, "createUser");
        assert!(
            text.contains("return { id: input.email } as User;"),
            "{text}"
        );
        assert!(
            !text.contains("return undefined as unknown as User"),
            "{text}"
        );
        assert!(!text.contains("NotImplementedError"), "{text}");
    }

    #[test]
    fn draft_without_code_keeps_a_visible_stub() {
        let draft = draft();
        let text = render_draft(Stack::TypeScript, &draft, "createUser");
        assert!(
            text.contains("return undefined as unknown as User"),
            "{text}"
        );
    }

    fn make_input<'a>(
        root: &'a Path,
        blueprint: &'a ProjectBlueprint,
        schemas: &'a [SchemaRecord],
        drafts: &'a [DraftFnRecord],
        overwrite: bool,
    ) -> GenerateInput<'a> {
        GenerateInput {
            root,
            blueprint: Some(blueprint),
            schemas,
            drafts,
            overwrite,
        }
    }

    #[test]
    fn safe_join_rejects_absolute_parent_and_symlink_escapes() {
        let dir = TempDir::new("contain");
        assert!(safe_join(dir.path(), Path::new("/etc/passwd")).is_err());
        assert!(safe_join(dir.path(), Path::new("../outside.ts")).is_err());
        assert!(safe_join(dir.path(), Path::new("ok/../escape.ts")).is_err());

        let outside = TempDir::new("outside");
        let link = dir.path().join("linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).expect("symlink");
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(outside.path(), &link).expect("symlink");
        assert!(safe_join(dir.path(), Path::new("linked/models.ts")).is_err());
    }

    #[test]
    fn plan_and_apply_refuse_a_symlinked_directory_escape() {
        let dir = TempDir::new("symlink-plan");
        let outside = TempDir::new("symlink-outside");
        let link = dir.path().join("src");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).expect("symlink");
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(outside.path(), &link).expect("symlink");
        let blueprint = blueprint("TypeScript", None);
        let schemas = [schema()];
        let drafts: [DraftFnRecord; 0] = [];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        assert!(plan_generation(&input).is_err(), "plan must refuse");

        let plan = GeneratePlan {
            files: vec![GeneratedFile {
                path: "src/models.ts".to_owned(),
                action: "created".to_owned(),
                bytes: 1,
                diff: String::new(),
                generated: false,
            }],
            ..Default::default()
        };
        assert!(
            apply_generation(&input, &plan).is_err(),
            "apply must refuse"
        );
        assert!(!outside.path().join("models.ts").exists());
    }

    #[test]
    fn typescript_plan_creates_schema_and_draft_with_markers_and_links() {
        let dir = TempDir::new("ts-plan");
        let blueprint = blueprint("TypeScript", None);
        let schemas = [schema()];
        let drafts = [draft()];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);

        let plan = plan_generation(&input).expect("plan");
        assert_eq!(plan.language, "TypeScript");
        assert_eq!(plan.created, 2);
        assert_eq!(plan.files.len(), 2);
        assert!(plan.files.iter().any(|file| file.path == "src/models.ts"));
        assert!(plan
            .files
            .iter()
            .any(|file| file.path == "src/accounts/create-user.ts"));
        assert_eq!(plan.links.len(), 1);
        assert_eq!(plan.links[0].fn_id, "fn_create_user");
        assert_eq!(plan.links[0].symbol, "createUser");
        assert_eq!(plan.links[0].file, "src/accounts/create-user.ts");

        apply_generation(&input, &plan).expect("apply");
        let schema_body =
            std::fs::read_to_string(dir.path().join("src/models.ts")).expect("schema file");
        assert!(schema_body.starts_with("// fnscope:generated"));
        assert!(schema_body.contains("export interface User"));
        let draft_body = std::fs::read_to_string(dir.path().join("src/accounts/create-user.ts"))
            .expect("draft file");
        assert!(draft_body.starts_with("// fnscope:generated"));
        assert!(draft_body.contains("fnscope:fn=fn_create_user"));
        assert!(draft_body.contains("export function createUser(input: CreateUserInput): User"));
        assert!(draft_body.contains("fnscope:step=step_1"));

        let second = plan_generation(&input).expect("second plan");
        assert_eq!(second.unchanged, 2);
        assert_eq!(second.created, 0);
        assert_eq!(second.updated, 0);
        assert!(second.files.iter().all(|file| file.diff.is_empty()));
    }

    #[test]
    fn each_stack_uses_the_contract_paths_and_markers() {
        let cases = [
            (
                "Python",
                "app/models.py",
                "app/accounts/create-user.py",
                "# fnscope:generated",
            ),
            (
                "Rust",
                "src/generated/models.rs",
                "src/generated/accounts/create-user.rs",
                "// fnscope:generated",
            ),
            (
                "Go",
                "internal/models/models.go",
                "internal/accounts/create-user.go",
                "// fnscope:generated",
            ),
            (
                "Java",
                "models.java",
                "accounts/create-user.java",
                "// fnscope:generated",
            ),
        ];
        for (language, schema_path, draft_path, marker) in cases {
            let dir = TempDir::new("stack");
            let blueprint = blueprint(language, None);
            let schemas = [schema()];
            let drafts = [draft()];
            let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
            let plan = plan_generation(&input).expect("plan");
            assert!(
                plan.files.iter().any(|file| file.path == schema_path),
                "{language} schema path"
            );
            assert!(
                plan.files.iter().any(|file| file.path == draft_path),
                "{language} draft path"
            );
            apply_generation(&input, &plan).expect("apply");
            let body = std::fs::read_to_string(dir.path().join(draft_path)).expect("draft");
            assert!(body.starts_with(marker), "{language} marker");
            assert!(body.contains("fnscope:fn=fn_create_user"));
        }
    }

    #[test]
    fn prisma_database_moves_the_schema_file() {
        let dir = TempDir::new("prisma");
        let blueprint = blueprint("TypeScript", Some(" Prisma "));
        let schemas = [schema()];
        let drafts = [draft()];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        let plan = plan_generation(&input).expect("plan");
        assert!(plan
            .files
            .iter()
            .any(|file| file.path == "prisma/schema.prisma"));
        assert!(plan
            .files
            .iter()
            .any(|file| file.path == "src/accounts/create-user.ts"));
        apply_generation(&input, &plan).expect("apply");
        let body = std::fs::read_to_string(dir.path().join("prisma/schema.prisma"))
            .expect("prisma schema");
        assert!(body.starts_with("// fnscope:generated"));
        assert!(body.contains("model User {"));
    }

    #[test]
    fn unmarked_targets_are_blocked_until_overwrite() {
        let dir = TempDir::new("blocked");
        let blueprint = blueprint("TypeScript", None);
        let schemas: [SchemaRecord; 0] = [];
        let drafts = [draft()];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        let target = dir.path().join("src/accounts/create-user.ts");
        std::fs::create_dir_all(target.parent().expect("parent")).expect("parent dir");
        std::fs::write(&target, "export function createUser() {}\n").expect("hand file");

        let plan = plan_generation(&input).expect("plan");
        let blocked = plan
            .files
            .iter()
            .find(|file| file.path == "src/accounts/create-user.ts")
            .expect("draft file");
        assert_eq!(blocked.action, "blocked");
        assert_eq!(blocked.generated, false);
        assert!(!blocked.diff.is_empty());
        assert_eq!(plan.blocked, 1);
        apply_generation(&input, &plan).expect("apply skips blocked");
        assert_eq!(
            std::fs::read_to_string(&target).expect("unchanged"),
            "export function createUser() {}\n"
        );

        let overwrite = make_input(dir.path(), &blueprint, &schemas, &drafts, true);
        let plan = plan_generation(&overwrite).expect("overwrite plan");
        let updated = plan
            .files
            .iter()
            .find(|file| file.path == "src/accounts/create-user.ts")
            .expect("draft file");
        assert_eq!(updated.action, "updated");
        apply_generation(&overwrite, &plan).expect("apply");
        let body = std::fs::read_to_string(&target).expect("written");
        assert!(body.starts_with("// fnscope:generated"));
    }

    #[test]
    fn apply_is_idempotent_and_dry_run_writes_nothing() {
        let dir = TempDir::new("idempotent");
        let blueprint = blueprint("Python", None);
        let schemas = [schema()];
        let drafts = [draft()];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        let plan = plan_generation(&input).expect("plan");
        assert!(
            !dir.path().join("app/models.py").exists(),
            "plan is read-only"
        );
        apply_generation(&input, &plan).expect("first apply");
        let first =
            std::fs::read_to_string(dir.path().join("app/accounts/create-user.py")).expect("draft");
        let second_plan = plan_generation(&input).expect("second plan");
        assert_eq!(second_plan.unchanged, 2);
        apply_generation(&input, &second_plan).expect("second apply");
        let second = std::fs::read_to_string(dir.path().join("app/accounts/create-user.py"))
            .expect("draft again");
        assert_eq!(first, second);
    }

    #[test]
    fn empty_blueprint_produces_no_files() {
        let dir = TempDir::new("fallback");
        let schemas: [SchemaRecord; 0] = [];
        let drafts: [DraftFnRecord; 0] = [];
        let input = GenerateInput {
            root: dir.path(),
            blueprint: None,
            schemas: &schemas,
            drafts: &drafts,
            overwrite: false,
        };
        let plan = plan_generation(&input).expect("plan");
        assert_eq!(plan.language, "text");
        // Nothing authored yet means nothing to write, not an empty schema file.
        assert!(plan.files.is_empty());
        assert_eq!(plan.created, 0);
        assert!(plan.links.is_empty());
    }

    #[test]
    fn draft_module_paths_consolidate_exports_without_clobbering() {
        let dir = TempDir::new("module-paths");
        let blueprint = blueprint("TypeScript", None);
        let schemas = [schema()];
        let mut validate = draft();
        validate.id = "dfn_validate".to_owned();
        validate.name = "validateGuestInput".to_owned();
        validate.module = Some("src/validation/hotelValidation.ts".to_owned());
        validate.steps[0].code = "return true;".to_owned();
        let mut calculate = draft();
        calculate.id = "dfn_total".to_owned();
        calculate.name = "calculateStayTotal".to_owned();
        calculate.module = Some("src/validation/hotelValidation.ts".to_owned());
        calculate.steps[0].code = "return 100;".to_owned();
        let mut create = draft();
        create.id = "dfn_create".to_owned();
        create.name = "createReservation".to_owned();
        create.module = Some("src/services/bookingService.ts".to_owned());
        create.steps[0].code = "return null;".to_owned();
        let drafts = [validate, calculate, create];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);

        let plan = plan_generation(&input).expect("plan");
        let paths: Vec<&str> = plan.files.iter().map(|file| file.path.as_str()).collect();
        assert!(paths.contains(&"src/validation/hotelValidation.ts"));
        assert!(paths.contains(&"src/services/bookingService.ts"));
        assert!(!paths.iter().any(|path| path.contains("src-validation")));
        assert_eq!(plan.files.len(), 3, "schema + two module files");
        assert_eq!(plan.links.len(), 3);
        assert!(plan
            .links
            .iter()
            .all(|link| !link.file.contains("validate-guest-input")));

        apply_generation(&input, &plan).expect("apply");
        let validation =
            std::fs::read_to_string(dir.path().join("src/validation/hotelValidation.ts"))
                .expect("validation module");
        assert!(validation.starts_with("// fnscope:generated"));
        assert!(validation.contains("export function validateGuestInput"));
        assert!(validation.contains("export function calculateStayTotal"));
        assert!(validation.contains("fnscope:fn=dfn_validate"));
        assert!(validation.contains("fnscope:fn=dfn_total"));
        let service = std::fs::read_to_string(dir.path().join("src/services/bookingService.ts"))
            .expect("service module");
        assert!(service.contains("export function createReservation"));
        let second = plan_generation(&input).expect("second plan");
        assert_eq!(second.unchanged, 3, "consolidated modules are idempotent");
    }

    #[test]
    fn shared_simple_module_fans_into_one_file() {
        let dir = TempDir::new("shared-module");
        let blueprint = blueprint("TypeScript", None);
        let schemas: [SchemaRecord; 0] = [];
        let mut first = draft();
        first.module = Some("Accounts".to_owned());
        let mut second = draft();
        second.id = "dfn_update_user".to_owned();
        second.name = "updateUser".to_owned();
        second.module = Some("Accounts".to_owned());
        let drafts = [first, second];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        let plan = plan_generation(&input).expect("plan");
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].path, "src/accounts.ts");
        assert_eq!(plan.links.len(), 2);
        apply_generation(&input, &plan).expect("apply");
        let body = std::fs::read_to_string(dir.path().join("src/accounts.ts")).expect("module");
        assert!(body.contains("export function createUser"));
        assert!(body.contains("export function updateUser"));
    }

    #[test]
    fn relation_comments_survive_schema_rendering() {
        let dir = TempDir::new("relations");
        let mut schema = schema();
        schema.relations.push(SchemaRelation {
            id: "rel_owner".to_owned(),
            kind: "hasMany".to_owned(),
            target_schema_id: "sch_order".to_owned(),
            source_field: None,
            label: Some("orders".to_owned()),
        });
        let blueprint = blueprint("Rust", None);
        let schemas = [schema];
        let drafts: [DraftFnRecord; 0] = [];
        let input = make_input(dir.path(), &blueprint, &schemas, &drafts, false);
        let plan = plan_generation(&input).expect("plan");
        apply_generation(&input, &plan).expect("apply");
        let body =
            std::fs::read_to_string(dir.path().join("src/generated/models.rs")).expect("schema");
        assert!(body.contains("// relation: hasMany -> sch_order orders"));
    }
}
