//! Resolves explicit composer context targets into bounded prompt context.
//!
//! The same block is appended for built-in, OpenCode and external engines.
//! Explicit targets cap at four and share a 12,000-character budget.

mod annotations;
mod draft;
mod goal_skill;
mod schema;
#[cfg(test)]
mod tests;
mod types;

use fnscope_model::{ContextRef, FnGraph};
use fnscope_store::Store;
use std::path::{Component, Path};
use std::sync::Arc;

use annotations::annotation_block;
use draft::draft_block;
use goal_skill::{goal_block, skill_block};
use schema::schema_block;
use types::type_block;

/// Most explicit targets accepted for one prompt.
pub const MAX_CONTEXT_REFS: usize = 4;
/// Shared character budget for all resolved mention targets.
pub const CONTEXT_REF_BUDGET: usize = 12_000;

const VIEW_IDS: [&str; 5] = ["story", "map", "split", "raw", "node"];

fn clip_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn safe_relative_file(id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let path = Path::new(id);
    !path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Resolves explicit mentions to a bounded prompt block. Errors are user-facing 400 messages.
pub fn resolve_context_refs(
    store: &Arc<Store>,
    root: &Path,
    graph: &FnGraph,
    scope_label: &str,
    refs: &[ContextRef],
) -> Result<String, String> {
    let mut unique: Vec<(String, String)> = Vec::new();
    for item in refs {
        let kind = item.kind.trim().to_ascii_lowercase();
        let kind = if kind == "model" {
            "type".to_owned()
        } else {
            kind
        };
        let id = item.id.trim().to_owned();
        if kind.is_empty() {
            return Err("context target kind is required".to_owned());
        }
        if kind != "project" && kind != "goal" && kind != "skill" && id.is_empty() {
            return Err(format!("context target id is required for {kind}"));
        }
        if !unique.contains(&(kind.clone(), id.clone())) {
            unique.push((kind, id));
        }
    }
    if unique.len() > MAX_CONTEXT_REFS {
        return Err(format!(
            "at most {MAX_CONTEXT_REFS} context targets are allowed per prompt"
        ));
    }
    if unique.is_empty() {
        return Ok(String::new());
    }

    let mut blocks: Vec<String> = Vec::new();
    for (kind, id) in unique {
        let block = match kind.as_str() {
            "project" => {
                let (scope, _) = super::build_scope_context(graph, scope_label);
                format!("Context target: project \"{scope_label}\"\n{scope}")
            }
            "view" => {
                if !VIEW_IDS.contains(&id.as_str()) {
                    return Err(format!("unknown context target: view:{id}"));
                }
                format!(
                    "Context target: view `{id}` (the current canvas view; use the screen snapshot for visible selection)."
                )
            }
            "schema" => {
                let schema = store
                    .get_schema(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: schema:{id}"))?;
                schema_block(store, root, &schema)
            }
            "type" => {
                let definition = store
                    .get_type(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: type:{id}"))?;
                type_block(store, root, &definition)
            }
            "draft" => {
                let draft = store
                    .get_draft(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: draft:{id}"))?;
                draft_block(&draft)
            }
            "annotation" => annotation_block(store, root, &id)?,
            "function" => {
                if !graph.functions.iter().any(|function| function.id == id) {
                    return Err(format!("unknown context target: function:{id}"));
                }
                let (text, _) = super::build_context(graph, scope_label, &id, &[])?;
                text
            }
            "file" => {
                if !safe_relative_file(&id) {
                    return Err(format!("invalid file context target: {id}"));
                }
                let functions: Vec<_> = graph
                    .functions
                    .iter()
                    .filter(|function| function.file_path == id)
                    .collect();
                let mut out = format!("Context target: file `{id}`\n");
                if functions.is_empty() {
                    out.push_str("No scanned functions in this file.\n");
                } else {
                    out.push_str("Functions in file:\n");
                    for function in functions {
                        out.push_str(&format!(
                            "- {} ({}) line {} id {}\n",
                            function.name, function.module, function.line, function.id
                        ));
                    }
                }
                let path = root.join(&id);
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let total = text.chars().count();
                    if total > 4_000 {
                        out.push_str(&format!(
                            "Source excerpt (first 4000 of {total} characters; not the whole file):\n"
                        ));
                    } else {
                        out.push_str("Source excerpt:\n");
                    }
                    out.push_str(&clip_chars(&text, 4_000));
                    out.push('\n');
                }
                out
            }
            "goal" => goal_block(store, root, &id)?,
            "skill" => skill_block(store, root, &id)?,
            other => return Err(format!("unknown context target kind: {other}")),
        };
        blocks.push(block.trim().to_owned());
    }

    let mut out = String::from(
        "Mentioned context targets:\nTreat these mentioned targets as the subject unless the question says otherwise.\n",
    );
    let mut used = 0usize;
    let mut truncated = false;
    for (index, block) in blocks.iter().enumerate() {
        let remaining = CONTEXT_REF_BUDGET.saturating_sub(used);
        if remaining == 0 {
            truncated = true;
            break;
        }
        let clipped = clip_chars(block, remaining);
        let spent = clipped.chars().count();
        used += spent;
        out.push('\n');
        out.push_str(&clipped);
        out.push('\n');
        if spent < block.chars().count() {
            truncated = true;
            let omitted = blocks.len().saturating_sub(index + 1);
            out.push_str(&format!(
                "[context truncated at {CONTEXT_REF_BUDGET} chars; {omitted} more target(s) omitted]\n"
            ));
            break;
        }
    }
    if truncated && !out.contains("[context truncated") {
        out.push_str(&format!(
            "[context truncated at {CONTEXT_REF_BUDGET} chars]\n"
        ));
    }
    Ok(out.trim_end().to_owned())
}
