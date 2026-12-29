//! Resolves explicit composer context targets into typed prompt blocks.
//!
//! The same blocks are appended for built-in, OpenCode and external engines.
//! Explicit targets cap at four; content is complete (the assembler budget and
//! spill own any inline cut).

mod annotations;
mod block;
mod draft;
mod file;
mod goal_skill;
mod schema;
#[cfg(test)]
mod tests;
mod types;

use fnscope_model::{ContextRef, FnGraph};
use fnscope_store::Store;
use std::collections::HashSet;
use std::path::{Component, Path};
use std::sync::Arc;

use annotations::annotation_block;
pub(crate) use block::RefBlock;
use block::{FileFunction, FileTarget};
use draft::draft_block;
use goal_skill::{goal_block, skill_block};
use schema::schema_block;
use types::type_block;

use super::function::{build_context_struct, claims_for_context};
use super::render::{render_prompt, PromptHead};
pub(crate) use file::render_file_block;

/// Most explicit targets accepted for one prompt.
pub const MAX_CONTEXT_REFS: usize = 4;

/// Lead-in for the explicit-target group in the prompt.
pub(crate) const REFS_INTRO: &str =
    "Mentioned context targets:\nTreat these mentioned targets as the subject unless the question says otherwise.";

const VIEW_IDS: [&str; 5] = ["story", "map", "split", "raw", "node"];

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

fn normalized_ref(item: &ContextRef) -> Result<(String, String), String> {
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
    Ok((kind, id))
}

fn normalize_refs(refs: &[ContextRef]) -> Result<Vec<(String, String)>, String> {
    let mut unique: Vec<(String, String)> = Vec::new();
    for item in refs {
        let key = normalized_ref(item)?;
        if !unique.contains(&key) {
            unique.push(key);
        }
    }
    if unique.len() > MAX_CONTEXT_REFS {
        return Err(format!(
            "at most {MAX_CONTEXT_REFS} context targets are allowed per prompt"
        ));
    }
    Ok(unique)
}

/// Notes for identical `(kind, id)` targets collapsed by normalization.
pub(crate) fn duplicate_ref_notes(refs: &[ContextRef]) -> Vec<String> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut notes = Vec::new();
    for item in refs {
        let Ok(key) = normalized_ref(item) else {
            continue;
        };
        if seen.contains(&key) {
            notes.push(format!(
                "context target `{}:{}` (duplicate target)",
                key.0, key.1
            ));
        } else {
            seen.push(key);
        }
    }
    notes
}

/// Resolves explicit targets into typed blocks with complete bodies.
pub(crate) fn resolve_blocks(
    store: &Arc<Store>,
    root: &Path,
    graph: &FnGraph,
    scope_label: &str,
    refs: &[ContextRef],
) -> Result<Vec<RefBlock>, String> {
    let unique = normalize_refs(refs)?;
    let mut blocks = Vec::with_capacity(unique.len());
    for (kind, id) in unique {
        let block = match kind.as_str() {
            "project" => RefBlock {
                kind: kind.clone(),
                id: String::new(),
                name: scope_label.to_owned(),
                body: format!(
                    "Context target: project \"{scope_label}\"\n{}",
                    super::scope::scope_index_block(graph)
                ),
                claims: Vec::new(),
                goal_id: None,
                skill_id: None,
                is_scope: true,
                is_view: false,
                file: None,
            },
            "view" => {
                if !VIEW_IDS.contains(&id.as_str()) {
                    return Err(format!("unknown context target: view:{id}"));
                }
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: id.clone(),
                    body: format!(
                        "Context target: view `{id}` (the current canvas view; use the screen snapshot for visible selection)."
                    ),
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: true,
                    file: None,
                }
            }
            "schema" => {
                let schema = store
                    .get_schema(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: schema:{id}"))?;
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: schema.name.clone(),
                    body: schema_block(store, root, &schema),
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            "type" => {
                let definition = store
                    .get_type(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: type:{id}"))?;
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: definition.name.clone(),
                    body: type_block(store, root, &definition),
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            "draft" => {
                let draft = store
                    .get_draft(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: draft:{id}"))?;
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: draft.name.clone(),
                    body: draft_block(&draft),
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            "annotation" => RefBlock {
                kind: kind.clone(),
                id: id.clone(),
                name: if id == "all" {
                    "all open".to_owned()
                } else {
                    id.clone()
                },
                body: annotation_block(store, root, &id)?,
                claims: Vec::new(),
                goal_id: None,
                skill_id: None,
                is_scope: false,
                is_view: false,
                file: None,
            },
            "function" => {
                if !graph.functions.iter().any(|function| function.id == id) {
                    return Err(format!("unknown context target: function:{id}"));
                }
                let context = build_context_struct(graph, scope_label, &id, &[])?;
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: context.name.clone(),
                    body: render_prompt(&context, PromptHead::Target),
                    claims: claims_for_context(&context),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            "file" => {
                if !safe_relative_file(&id) {
                    return Err(format!("invalid file context target: {id}"));
                }
                let functions = graph
                    .functions
                    .iter()
                    .filter(|function| function.file_path == id)
                    .map(|function| FileFunction {
                        id: function.id.clone(),
                        name: function.name.clone(),
                        module: function.module.clone(),
                        line: function.line,
                    })
                    .collect::<Vec<_>>();
                let path = root.join(&id);
                let text = match std::fs::read_to_string(&path) {
                    Ok(text) => Ok(text),
                    Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                        Err("file is not UTF-8 text".to_owned())
                    }
                    Err(error) => Err(error.to_string()),
                };
                RefBlock {
                    kind: kind.clone(),
                    id: id.clone(),
                    name: id.clone(),
                    body: String::new(),
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: Some(FileTarget { functions, text }),
                }
            }
            "goal" => {
                let goal = goal_block(store, root, &id)?;
                RefBlock {
                    kind: kind.clone(),
                    id: goal.id.clone(),
                    name: goal.title.clone(),
                    body: goal.body,
                    claims: Vec::new(),
                    goal_id: Some(goal.id),
                    skill_id: None,
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            "skill" => {
                let skill = skill_block(store, root, &id)?;
                RefBlock {
                    kind: kind.clone(),
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    body: skill.body,
                    claims: Vec::new(),
                    goal_id: None,
                    skill_id: Some(skill.id),
                    is_scope: false,
                    is_view: false,
                    file: None,
                }
            }
            other => return Err(format!("unknown context target kind: {other}")),
        };
        blocks.push(block);
    }
    Ok(blocks)
}

/// Compatibility wrapper: resolves targets to one complete prompt block.
pub fn resolve_context_refs(
    store: &Arc<Store>,
    root: &Path,
    graph: &FnGraph,
    scope_label: &str,
    refs: &[ContextRef],
) -> Result<String, String> {
    let blocks = resolve_blocks(store, root, graph, scope_label, refs)?;
    if blocks.is_empty() {
        return Ok(String::new());
    }
    let included = HashSet::new();
    let coverage = super::sections::Coverage::default();
    let mut out = String::from(REFS_INTRO);
    for block in &blocks {
        let body = match &block.file {
            Some(target) => render_file_block(&block.id, target, &coverage, false, &included).body,
            None => block.body.clone(),
        };
        out.push('\n');
        out.push_str(body.trim());
        out.push('\n');
    }
    Ok(out.trim_end().to_owned())
}
