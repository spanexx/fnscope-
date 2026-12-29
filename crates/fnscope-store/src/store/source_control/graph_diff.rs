use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, builtin_skills, default_skill, is_builtin_skill_id, skill_folder_slug,
    skill_slug, Annotation, AnnotationAnchor, AnnotationCounts, AnnotationDetail, AnnotationReply,
    BlueprintSnapshot, CallerRef, ChangeBlueprint, ChangeCounts, ChangePatch, DraftFnInput,
    DraftFnRecord, DraftFnStep, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord,
    FnSchemaEdge, FunctionSchemaLink, GoalContext, GoalRecord, GoalRevision, GoalState, Parameter,
    PlanPatch, PlanRecord, ProjectBlueprint, Purity, ReturnField, ReturnShape, ScannedMerge,
    SchemaField, SchemaRecord, SchemaRelation, SkillRecord, Step, StepKind, SymbolBreadcrumb,
    TypeDefinition, DEFAULT_SKILL_ID, GOAL_FILE_PATH,
};
use rusqlite::{params, Connection, OptionalExtension};

/// Looks up a project row by canonical root, or `None` when it is not registered.
pub(crate) fn project_id_for(connection: &Connection, key: &str) -> Result<Option<i64>> {
    Ok(connection
        .query_row("SELECT id FROM projects WHERE root = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

/// One function row read before a rescan replaces the graph.
pub(crate) struct StoredFunction {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) file_path: String,
    pub(crate) line: i64,
    pub(crate) ast_hash: String,
    pub(crate) source_code: String,
    pub(crate) description: String,
}

/// One step row read before a rescan replaces the graph.
pub(crate) struct StoredStep {
    pub(crate) id: String,
    pub(crate) code_hash: Option<String>,
    pub(crate) code: String,
}

/// One classified row waiting to be written to the change ledger.
pub(crate) struct PendingGraphChange {
    pub(crate) function_id: String,
    pub(crate) function_name: String,
    pub(crate) file_path: String,
    pub(crate) change_kind: String,
    pub(crate) added_lines: i64,
    pub(crate) removed_lines: i64,
    pub(crate) diff_text: Option<String>,
    pub(crate) prev_ast_hash: Option<String>,
    pub(crate) next_ast_hash: Option<String>,
    pub(crate) changed_step_ids_json: Option<String>,
}

/// Reads the stored function rows in graph order, before they are deleted.
pub(crate) fn load_stored_functions(
    transaction: &rusqlite::Transaction<'_>,
    project_id: i64,
) -> Result<Vec<StoredFunction>> {
    let mut statement = transaction.prepare(
        "SELECT id, name, file_path, line, ast_hash, source_code, description
         FROM functions WHERE project_id = ?1 ORDER BY position",
    )?;
    let rows = statement.query_map([project_id], |row| {
        Ok(StoredFunction {
            id: row.get(0)?,
            name: row.get(1)?,
            file_path: row.get(2)?,
            line: row.get(3)?,
            ast_hash: row.get(4)?,
            source_code: row.get(5)?,
            description: row.get(6)?,
        })
    })?;
    let mut functions = Vec::new();
    for row in rows {
        functions.push(row?);
    }
    Ok(functions)
}

/// Reads one function's stored steps for the changed-step LCS.
pub(crate) fn load_stored_steps(
    transaction: &rusqlite::Transaction<'_>,
    project_id: i64,
    function_id: &str,
) -> Result<Vec<StoredStep>> {
    let mut statement = transaction.prepare(
        "SELECT id, code_hash, code FROM steps
         WHERE project_id = ?1 AND function_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, function_id], |row| {
        Ok(StoredStep {
            id: row.get(0)?,
            code_hash: row.get(1)?,
            code: row.get(2)?,
        })
    })?;
    let mut steps = Vec::new();
    for row in rows {
        steps.push(row?);
    }
    Ok(steps)
}

/// Classifies old versus new functions by stable id, then pairs leftover rows.
///
/// Id join wins: an equal id with a new AST hash is `modified`, an equal hash with
/// new source text is `formatted` and an equal hash/source with a new file is
/// `moved`. A line-only shift is deliberately not a ledger row, but it still
/// returns `dirty = true` so the caller rewrites the rows instead of keeping
/// stale line numbers. Leftover pairs with equal name and AST hash are the same
/// function under a new id, so they become `moved` instead of one removal plus
/// one addition. The returned flag means "the stored rows differ even though the
/// ledger is empty".
pub(crate) fn classify_graph_changes(
    transaction: &rusqlite::Transaction<'_>,
    project_id: Option<i64>,
    old_functions: &[StoredFunction],
    new_functions: &[FnRecord],
) -> Result<(Vec<PendingGraphChange>, bool)> {
    let mut old_by_id: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, function) in old_functions.iter().enumerate() {
        old_by_id.insert(function.id.as_str(), index);
    }
    let mut consumed = vec![false; old_functions.len()];
    let mut changes = Vec::new();
    let mut new_only = Vec::new();
    let mut dirty = old_functions
        .iter()
        .map(|function| function.id.as_str())
        .ne(new_functions.iter().map(|function| function.id.as_str()));

    for function in new_functions {
        match old_by_id.get(function.id.as_str()) {
            Some(&index) => {
                consumed[index] = true;
                let old = &old_functions[index];
                // Line-only shifts are metadata, not a change worth a badge, but
                // they must still be written back or the stored line goes stale.
                if old.line != function.line as i64 {
                    dirty = true;
                }
                // A description edit does not touch source or ast hash; it still
                // has to invalidate the served graph.
                if old.description != function.description {
                    dirty = true;
                }
                let kind = if old.ast_hash != function.ast_hash {
                    Some("modified")
                } else if old.source_code != function.source_code {
                    Some("formatted")
                } else if old.file_path != function.file_path {
                    Some("moved")
                } else {
                    None
                };
                if let Some(kind) = kind {
                    changes.push(build_graph_change(
                        transaction,
                        project_id,
                        Some(old),
                        Some(function),
                        kind,
                    )?);
                }
            }
            None => new_only.push(function),
        }
    }

    let mut old_only: Vec<usize> = (0..old_functions.len())
        .filter(|index| !consumed[*index])
        .collect();
    for function in new_only {
        let paired = old_only.iter().position(|index| {
            let old = &old_functions[*index];
            old.name == function.name && old.ast_hash == function.ast_hash
        });
        match paired {
            Some(position) => {
                let old_index = old_only.remove(position);
                changes.push(build_graph_change(
                    transaction,
                    project_id,
                    Some(&old_functions[old_index]),
                    Some(function),
                    "moved",
                )?);
            }
            None => changes.push(build_graph_change(
                transaction,
                project_id,
                None,
                Some(function),
                "added",
            )?),
        }
    }
    for index in old_only {
        changes.push(build_graph_change(
            transaction,
            project_id,
            Some(&old_functions[index]),
            None,
            "removed",
        )?);
    }
    Ok((changes, dirty))
}

/// Builds one ledger row, including its bounded diff and changed step ids.
pub(crate) fn build_graph_change(
    transaction: &rusqlite::Transaction<'_>,
    project_id: Option<i64>,
    old: Option<&StoredFunction>,
    new: Option<&FnRecord>,
    change_kind: &str,
) -> Result<PendingGraphChange> {
    let old_source = old
        .map(|function| function.source_code.as_str())
        .unwrap_or("");
    let new_source = new
        .map(|function| function.source_code.as_str())
        .unwrap_or("");
    let (added_lines, removed_lines, diff_text) = line_diff(old_source, new_source);
    let changed_step_ids_json = match (change_kind, old, new, project_id) {
        ("modified" | "moved" | "formatted", Some(old), Some(new), Some(project_id)) => {
            let old_steps = load_stored_steps(transaction, project_id, &old.id)?;
            changed_step_ids_json(&old_steps, &new.steps)
        }
        _ => None,
    };
    Ok(PendingGraphChange {
        function_id: new
            .map(|function| function.id.clone())
            .or_else(|| old.map(|function| function.id.clone()))
            .unwrap_or_default(),
        function_name: new
            .map(|function| function.name.clone())
            .or_else(|| old.map(|function| function.name.clone()))
            .unwrap_or_default(),
        file_path: new
            .map(|function| function.file_path.clone())
            .or_else(|| old.map(|function| function.file_path.clone()))
            .unwrap_or_default(),
        change_kind: change_kind.to_owned(),
        added_lines,
        removed_lines,
        diff_text,
        prev_ast_hash: old.map(|function| function.ast_hash.clone()),
        next_ast_hash: new.map(|function| function.ast_hash.clone()),
        changed_step_ids_json,
    })
}

/// Step cap for the changed-step LCS.
///
/// The table is O(old × new); past 400 steps a rescan would spend more memory and
/// time than the UI hint is worth, so the ledger stores no step ids instead.
pub(crate) const MAX_STEP_LCS: usize = 400;

/// Step identity for the change LCS: the code hash when present, else normalized code.
pub(crate) fn step_lcs_key(code_hash: Option<&str>, code: &str) -> String {
    match code_hash {
        Some(hash) => format!("hash:{hash}"),
        None => format!(
            "code:{}",
            code.split_whitespace().collect::<Vec<_>>().join(" ")
        ),
    }
}

/// JSON `{"added":[…],"removed":[…]}` for a changed function, or `None`.
pub(crate) fn changed_step_ids_json(old: &[StoredStep], new: &[Step]) -> Option<String> {
    if old.len() > MAX_STEP_LCS || new.len() > MAX_STEP_LCS {
        return None;
    }
    let old_keys: Vec<String> = old
        .iter()
        .map(|step| step_lcs_key(step.code_hash.as_deref(), &step.code))
        .collect();
    let new_keys: Vec<String> = new
        .iter()
        .map(|step| step_lcs_key(step.code_hash.as_deref(), &step.code))
        .collect();
    let matches = lcs_pairs(&old_keys, &new_keys);
    let matched_old: BTreeSet<usize> = matches.iter().map(|(old, _)| *old).collect();
    let matched_new: BTreeSet<usize> = matches.iter().map(|(_, new)| *new).collect();
    let removed: Vec<&str> = old
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_old.contains(index))
        .map(|(_, step)| step.id.as_str())
        .collect();
    let added: Vec<&str> = new
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_new.contains(index))
        .map(|(_, step)| step.id.as_str())
        .collect();
    if added.is_empty() && removed.is_empty() {
        return None;
    }
    serde_json::to_string(&serde_json::json!({ "added": added, "removed": removed })).ok()
}

/// Index pairs of one longest common subsequence, shared by steps and source lines.
pub(crate) fn lcs_pairs<T: Eq>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let rows = old.len();
    let cols = new.len();
    if rows == 0 || cols == 0 {
        return Vec::new();
    }
    let width = cols + 1;
    let mut table = vec![0u32; (rows + 1) * width];
    for row in (0..rows).rev() {
        for col in (0..cols).rev() {
            table[row * width + col] = if old[row] == new[col] {
                table[(row + 1) * width + col + 1] + 1
            } else {
                table[(row + 1) * width + col].max(table[row * width + col + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut row, mut col) = (0, 0);
    while row < rows && col < cols {
        if old[row] == new[col] {
            pairs.push((row, col));
            row += 1;
            col += 1;
        } else if table[(row + 1) * width + col] >= table[row * width + col + 1] {
            row += 1;
        } else {
            col += 1;
        }
    }
    pairs
}

/// Line cap for the source diff; the LCS table is quadratic, so larger functions
/// still get line counts but no stored diff text.
pub(crate) const MAX_DIFF_LINES: usize = 1200;
/// Hard cap on one stored diff, keeping ledger rows small.
pub(crate) const MAX_DIFF_CHARS: usize = 4000;
/// Marker appended when a diff does not fit the cap.
pub(crate) const DIFF_TRUNCATED: &str = "[... diff truncated ...]\n";

/// LCS line diff returning added/removed counts and a bounded unified diff.
pub(crate) fn line_diff(old: &str, new: &str) -> (i64, i64, Option<String>) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    if old_lines.len() > MAX_DIFF_LINES || new_lines.len() > MAX_DIFF_LINES {
        if old == new {
            return (0, 0, None);
        }
        return (
            new_lines.len() as i64,
            old_lines.len() as i64,
            Some(format!("--- previous\n+++ current\n{DIFF_TRUNCATED}")),
        );
    }
    let matches = lcs_pairs(&old_lines, &new_lines);
    let mut operations: Vec<(char, &str)> = Vec::new();
    let (mut old_index, mut new_index) = (0, 0);
    let mut sentinel = matches;
    sentinel.push((old_lines.len(), new_lines.len()));
    for (match_old, match_new) in sentinel {
        while old_index < match_old {
            operations.push(('-', old_lines[old_index]));
            old_index += 1;
        }
        while new_index < match_new {
            operations.push(('+', new_lines[new_index]));
            new_index += 1;
        }
        if match_old < old_lines.len() {
            operations.push((' ', old_lines[match_old]));
            old_index = match_old + 1;
            new_index = match_new + 1;
        }
    }
    let added = operations
        .iter()
        .filter(|(prefix, _)| *prefix == '+')
        .count() as i64;
    let removed = operations
        .iter()
        .filter(|(prefix, _)| *prefix == '-')
        .count() as i64;
    if added == 0 && removed == 0 {
        return (0, 0, None);
    }
    let mut text = String::from("--- previous\n+++ current\n");
    let budget = MAX_DIFF_CHARS.saturating_sub(DIFF_TRUNCATED.len());
    let mut truncated = false;
    for (prefix, line) in &operations {
        let entry = format!("{prefix}{line}\n");
        if text.len() + entry.len() > budget {
            truncated = true;
            break;
        }
        text.push_str(&entry);
    }
    if truncated {
        text.push_str(DIFF_TRUNCATED);
    }
    (added, removed, Some(text))
}
