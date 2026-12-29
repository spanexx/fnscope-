//! Shared Change Blueprint preview validation used by HTTP and agent tools.

use fnscope_model::{step_code_hash, ChangeBlueprint, ChangePatch};
use fnscope_store::Store;
use serde::Deserialize;
use std::path::{Component, Path as FsPath};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewInput {
    #[serde(default)]
    title: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    annotation_ids: Vec<String>,
    #[serde(default)]
    plan_id: Option<String>,
    #[serde(default)]
    patch_id: Option<String>,
    #[serde(default)]
    strategy_id: String,
    #[serde(default)]
    patches: Vec<ChangePatch>,
}

pub(crate) fn safe_relative_file(id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let path = FsPath::new(id);
    !path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Finds the unique (or line-matched) occurrence of `old_text` and returns its byte offset.
pub(crate) fn locate_hunk(
    content: &str,
    patch: &ChangePatch,
    label: &str,
) -> Result<usize, String> {
    if patch.old_text.is_empty() {
        return Err(format!("{label}: oldText must not be empty"));
    }
    if patch.old_text == content {
        return Err(format!(
            "{label}: full-file rewrites are not allowed; provide a targeted hunk"
        ));
    }
    let mut offsets = Vec::new();
    let mut from = 0usize;
    while let Some(found) = content[from..].find(&patch.old_text) {
        let absolute = from + found;
        offsets.push(absolute);
        from = absolute + patch.old_text.len();
        if from >= content.len() {
            break;
        }
    }
    if offsets.is_empty() {
        return Err(format!("{label}: exact hunk not found in file"));
    }
    let line_of = |offset: usize| -> u32 {
        content[..offset]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count() as u32
            + 1
    };
    if let Some(start) = patch.start_line {
        let end = patch.end_line.unwrap_or(start);
        for offset in &offsets {
            let hunk_start = line_of(*offset);
            let hunk_end = line_of(offset + patch.old_text.len().saturating_sub(1));
            if hunk_start == start && hunk_end <= end {
                return Ok(*offset);
            }
        }
        return Err(format!(
            "{label}: hunk does not match startLine {start}..{end}"
        ));
    }
    if offsets.len() > 1 {
        return Err(format!(
            "{label}: hunk occurs {} times; narrow it or provide startLine/endLine",
            offsets.len()
        ));
    }
    Ok(offsets[0])
}

/// Validates targeted hunks, computes base hashes and stores a preview (never writes files).
pub(crate) fn create_preview(
    store: &Store,
    root: &str,
    input: PreviewInput,
) -> Result<ChangeBlueprint, String> {
    if input.title.trim().is_empty() {
        return Err("change preview title is required".to_owned());
    }
    if input.patches.is_empty() {
        return Err("a change preview needs at least one targeted patch".to_owned());
    }
    let root_path = FsPath::new(root);
    let mut patches = Vec::with_capacity(input.patches.len());
    for (index, patch) in input.patches.iter().enumerate() {
        let label = format!("patch {}", index + 1);
        let file_path = patch.file_path.trim();
        if !safe_relative_file(file_path) {
            return Err(format!("{label}: invalid relative file path `{file_path}`"));
        }
        let content = std::fs::read_to_string(root_path.join(file_path))
            .map_err(|error| format!("{label}: could not read `{file_path}`: {error}"))?;
        // Validate the hunk now; the same check runs again on apply.
        let _ = locate_hunk(&content, patch, &label)?;
        if matches!(
            (patch.start_line, patch.end_line),
            (Some(start), Some(end)) if start == 0 || end < start
        ) || patch.start_line.is_some() != patch.end_line.is_some()
        {
            return Err(format!("{label}: invalid line span"));
        }
        patches.push(ChangePatch {
            id: patch.id.trim().to_owned(),
            file_path: file_path.to_owned(),
            base_hash: step_code_hash(&content),
            start_line: patch.start_line,
            end_line: patch.end_line,
            old_text: patch.old_text.clone(),
            replacement: patch.replacement.clone(),
            status: "preview".to_owned(),
            applied_at: None,
        });
    }
    store
        .create_change_blueprint(
            root_path,
            &ChangeBlueprint {
                title: input.title.trim().to_owned(),
                summary: input.summary.trim().to_owned(),
                annotation_ids: input.annotation_ids.clone(),
                plan_id: input.plan_id.clone(),
                patch_id: input.patch_id.clone(),
                strategy_id: input.strategy_id.trim().to_owned(),
                patches,
                ..ChangeBlueprint::default()
            },
        )
        .map_err(|error| format!("could not create change preview: {error}"))
}
