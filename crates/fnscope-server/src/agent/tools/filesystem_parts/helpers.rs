use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::GOAL_FILE_PATH;
use fnscope_store::Store;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::core::*;
use super::runtime::*;

impl Tool for ListDirTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.list_dir",
            "List entries in one project directory. A trailing slash marks a directory.",
            &[("path", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let raw = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or(".");
        let path = if raw.trim().is_empty() {
            "."
        } else {
            raw.trim()
        };
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        if !target.is_dir() {
            return ToolResult::failed(format!("not a directory: {path}"));
        }
        let mut entries = Vec::new();
        let reader = match std::fs::read_dir(&target) {
            Ok(reader) => reader,
            Err(error) => return ToolResult::failed(format!("could not list {path}: {error}")),
        };
        for entry in reader.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let suffix = if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                "/"
            } else {
                ""
            };
            entries.push(format!("{name}{suffix}"));
        }
        entries.sort();
        entries.truncate(400);
        ToolResult::done(
            format!("listed {path} ({} entries)", entries.len()),
            json!({ "path": path, "entries": entries }),
        )
    }
}

/// Writes one UTF-8 file and rescans the project graph.
pub struct WriteFileTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl WriteFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for WriteFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.write_file",
            "Write a UTF-8 file inside the project, then rescan the graph. Requires approval.",
            &[("path", "string", true), ("content", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim();
        let content = call
            .args
            .get("content")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if path.is_empty() {
            return ToolResult::failed("path is required");
        }
        if is_goal_file_path(path) {
            return ToolResult::failed(
                "GOAL.md is approval-only; call goal.proposeEdit and approve it in the GOAL.md inspector",
            );
        }
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        if let Some(parent) = target.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                return ToolResult::failed(format!("could not create {path}: {error}"));
            }
        }
        let previous = std::fs::read_to_string(&target).unwrap_or_default();
        if let Err(error) = std::fs::write(&target, content) {
            return ToolResult::failed(format!("could not write {path}: {error}"));
        }
        let change = diff_summary(&previous, content);
        let functions = match rescan(&self.root, &self.store) {
            Ok(count) => count,
            Err(error) => {
                return ToolResult::failed(format!("wrote {path}, but rescan failed: {error}"))
            }
        };
        crate::agent::clock_hooks::record_edit(&self.store, &self.root, path, functions, "wrote");
        ToolResult::done(
            format!("wrote {path} and rescanned ({functions} functions)"),
            json!({
                "path": path,
                "bytes": content.len(),
                "functions": functions,
                "rescan": true,
                "linesAdded": change.added,
                "linesRemoved": change.removed,
                "diff": change.preview,
            }),
        )
    }
}

/// Replaces one exact fragment in a file, then rescans the graph.
pub struct PatchFileTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl PatchFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for PatchFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.patch_file",
            "Replace one exact fragment in a UTF-8 file, then rescan. Requires approval.",
            &[
                ("path", "string", true),
                ("find", "string", true),
                ("replace", "string", true),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim();
        let find = call
            .args
            .get("find")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let replace = call
            .args
            .get("replace")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if path.is_empty() || find.is_empty() {
            return ToolResult::failed("path and find are required");
        }
        if is_goal_file_path(path) {
            return ToolResult::failed(
                "GOAL.md is approval-only; call goal.proposeEdit and approve it in the GOAL.md inspector",
            );
        }
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        let current = match std::fs::read_to_string(&target) {
            Ok(text) => text,
            Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
        };
        if !current.contains(find) {
            return ToolResult::failed(format!("fragment not found in {path}"));
        }
        let next = current.replacen(find, replace, 1);
        let change = diff_summary(&current, &next);
        if let Err(error) = std::fs::write(&target, &next) {
            return ToolResult::failed(format!("could not write {path}: {error}"));
        }
        let functions = match rescan(&self.root, &self.store) {
            Ok(count) => count,
            Err(error) => {
                return ToolResult::failed(format!("patched {path}, but rescan failed: {error}"))
            }
        };
        crate::agent::clock_hooks::record_edit(&self.store, &self.root, path, functions, "patched");
        ToolResult::done(
            format!("patched {path} and rescanned ({functions} functions)"),
            json!({
                "path": path,
                "functions": functions,
                "rescan": true,
                "linesAdded": change.added,
                "linesRemoved": change.removed,
                "diff": change.preview,
            }),
        )
    }
}

/// One file change summary used by the UI diff pill.
pub(super) struct DiffSummary {
    pub(super) added: usize,
    pub(super) removed: usize,
    pub(super) preview: String,
}

/// Counts changed lines and builds a bounded unified-style preview.
pub(super) fn diff_summary(before: &str, after: &str) -> DiffSummary {
    use std::collections::BTreeMap;
    let mut balance: BTreeMap<&str, i64> = BTreeMap::new();
    for line in before.lines() {
        *balance.entry(line).or_default() -= 1;
    }
    for line in after.lines() {
        *balance.entry(line).or_default() += 1;
    }
    let mut removed = 0usize;
    let mut added = 0usize;
    let mut preview = String::from("--- before\n+++ after\n");
    let mut removed_lines = Vec::new();
    let mut added_lines = Vec::new();
    for (line, delta) in &balance {
        if *delta < 0 {
            removed += (-delta) as usize;
            if removed_lines.len() < 20 {
                removed_lines.push(*line);
            }
        } else if *delta > 0 {
            added += *delta as usize;
            if added_lines.len() < 20 {
                added_lines.push(*line);
            }
        }
    }
    for line in removed_lines {
        preview.push('-');
        preview.push_str(line);
        preview.push('\n');
    }
    for line in added_lines {
        preview.push('+');
        preview.push_str(line);
        preview.push('\n');
    }
    DiffSummary {
        added,
        removed,
        preview,
    }
}

/// Scans one project from disk and replaces its stored graph.
pub fn rescan(root: &Path, store: &Store) -> Result<usize, String> {
    let options = fnscope_core::ScanOptions {
        target_dir: root.to_path_buf(),
        ..Default::default()
    };
    let (graph, report) =
        fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())
            .map_err(|error| error.to_string())?;
    let display_root = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(".");
    store
        .upsert_graph(root, display_root, "", "", &graph)
        .map_err(|error| error.to_string())?;
    store
        .upsert_scanned_schemas(root, &report.schemas, &report.schema_links)
        .map_err(|error| error.to_string())?;
    Ok(graph.functions.len())
}

/// True when a workspace-relative path resolves to the approval-only goal file.
pub(super) fn is_goal_file_path(path: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/").eq_ignore_ascii_case(GOAL_FILE_PATH)
}

/// Removes a Windows verbatim prefix so canonical and caller paths compare equal.
fn strip_verbatim(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// True when `path` is `root` or inside it, tolerating Windows case/prefixes.
fn path_starts_with(path: &Path, root: &Path) -> bool {
    let path = strip_verbatim(path);
    let root = strip_verbatim(root);
    #[cfg(windows)]
    {
        let mut path_parts = path.components();
        for root_part in root.components() {
            let Some(path_part) = path_parts.next() else {
                return false;
            };
            if !path_part
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&root_part.as_os_str().to_string_lossy())
            {
                return false;
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        path.starts_with(&root)
    }
}

/// Resolves `relative` under `root`, rejecting `..`, absolute escapes and symlink escapes.
pub(crate) fn contained(root: &Path, relative: &str) -> Option<PathBuf> {
    let canonical_root = root.canonicalize().ok()?;
    let requested = Path::new(relative);
    let candidate = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        canonical_root.join(requested)
    };
    let normalized = normalize_lexically(&candidate);
    if candidate.exists() {
        let canonical = candidate.canonicalize().ok()?;
        return path_starts_with(&canonical, &canonical_root).then_some(canonical);
    }
    path_starts_with(&normalized, &canonical_root).then_some(normalized)
}
