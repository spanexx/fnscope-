//! Managed temporary spill files for oversized tool and runner output.
//!
//! Every spilled file lives under `<temp_dir>/fnscope-spill/<scope_id>/`, never
//! inside the user's repository. The model receives a bounded preview plus the
//! exact path so it can page through the complete content with workspace tools.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::temp_owner;

mod cleanup;
#[cfg(test)]
mod tests;

pub use cleanup::*;

/// Directory created beneath the system temp directory for every spill file.
pub const SPILL_DIR_NAME: &str = "fnscope-spill";
/// Inline character threshold above which an observation is spilled to disk.
pub const INLINE_OBSERVATION_CHARS: usize = 24_000;
/// Characters kept from the start of a spilled payload.
pub const HEAD_PREVIEW_CHARS: usize = 4_000;
/// Characters kept from the end of a spilled payload.
pub const TAIL_PREVIEW_CHARS: usize = 1_000;
/// Total-size cap for the spill root. A write that pushes the root above this
/// limit evicts the oldest files outside the scope folder being written, so
/// the active turn can still re-read its own spill while old turns do not
/// accumulate on disk.
pub const ROOT_CAP_BYTES: u64 = 64 * 1024 * 1024;
/// Per-scope cap; the active scope is trimmed too, keeping only the newest file
/// so a long turn cannot grow its own folder without bound.
pub const SCOPE_CAP_BYTES: u64 = 8 * 1024 * 1024;
/// Short TTL for turn-owned spill files so abandoned folders expire even
/// without a clean turn boundary.
pub const TURN_TTL: Duration = Duration::from_secs(30 * 60);

/// Scope ids whose spill folders this process created via [`write_file`].
///
/// Shutdown drains this set so it removes exactly this server's files and never
/// another running server's folders, which a delete-by-age sweep would touch.
static CREATED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Serializes cap enforcement so concurrent writes cannot both observe under-cap.
static CAP_LOCK: Mutex<()> = Mutex::new(());

/// Recovers the registry after a panicking test or handler instead of failing forever.
fn lock_created() -> MutexGuard<'static, BTreeSet<String>> {
    CREATED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Records one scope whose spill folder this process created.
pub fn record_scope(scope_id: &str) {
    lock_created().insert(scope_id.to_owned());
}

/// Scope ids recorded so far, sorted; each names one folder under [`spill_root`].
pub fn created_dirs() -> Vec<String> {
    lock_created().iter().cloned().collect()
}

/// Removes every spill folder this process created and returns how many were deleted.
///
/// Missing folders are not counted, so a second call returns zero.
pub fn remove_created_dirs() -> usize {
    let scopes: Vec<String> = {
        let mut created = lock_created();
        std::mem::take(&mut *created).into_iter().collect()
    };
    let mut removed = 0usize;
    for scope_id in scopes {
        let directory = scope_dir(&scope_id);
        if directory.exists() && remove_scope_dir(&scope_id).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Model-facing instruction embedded in every spill observation.
pub const SPILL_HINT: &str = "Full output saved to spillPath. Use workspace.read_file with offset/limit or workspace.search_file to inspect specific sections, and workspace.delete_temp_file when finished.";

/// Root directory holding every scope's spill folder.
pub fn spill_root() -> PathBuf {
    std::env::temp_dir().join(SPILL_DIR_NAME)
}

/// Effective spill directory for one scope id. Unsafe path characters are
/// replaced so a scope id can never escape the spill root.
pub fn scope_dir(scope_id: &str) -> PathBuf {
    spill_root().join(sanitize_component(scope_id))
}

/// Sanitizes one path component while preserving readable ids such as `s2.1`.
pub fn sanitize_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for (index, character) in value.chars().enumerate() {
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
            out.push(character);
        } else if character == '.' && index > 0 {
            out.push(character);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// Writes one complete UTF-8 spill file and returns its exact path.
pub fn write_file(scope_id: &str, file_name: &str, content: &str) -> std::io::Result<PathBuf> {
    write_file_in(&spill_root(), scope_id, file_name, content)
}

/// Testable write rooted at an explicit spill directory.
fn write_file_in(
    root: &Path,
    scope_id: &str,
    file_name: &str,
    content: &str,
) -> std::io::Result<PathBuf> {
    write_file_capped(
        root,
        scope_id,
        file_name,
        content,
        SCOPE_CAP_BYTES,
        ROOT_CAP_BYTES,
    )
}

/// Writes one spill file with explicit caps and sweeps expired turn files.
fn write_file_capped(
    root: &Path,
    scope_id: &str,
    file_name: &str,
    content: &str,
    scope_cap: u64,
    root_cap: u64,
) -> std::io::Result<PathBuf> {
    let directory = root.join(sanitize_component(scope_id));
    fs::create_dir_all(&directory)?;
    temp_owner::write_owner(&directory)?;
    let safe_name = sanitize_component(file_name);
    let path = directory.join(safe_name);
    fs::write(&path, content)?;
    // Only a successful write means this process owns the folder at shutdown.
    record_scope(scope_id);
    // Keep both the shared root and the active scope bounded under one lock.
    {
        let _guard = CAP_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = cleanup_expired_at(root, SystemTime::now(), TURN_TTL);
        enforce_scope_cap_at(&directory, scope_cap, &path);
        enforce_cap_at(root, root_cap, &directory);
    }
    Ok(path)
}

/// Removes one scope's spill folder when a turn ends.
pub struct TurnScopeGuard {
    /// Execution scope whose spill folder belongs to this turn.
    scope_id: String,
}

impl TurnScopeGuard {
    /// Arms cleanup for one turn-owned scope id.
    pub fn new(scope_id: impl Into<String>) -> Self {
        Self {
            scope_id: scope_id.into(),
        }
    }
}

impl Drop for TurnScopeGuard {
    fn drop(&mut self) {
        let _ = cleanup_turn(&self.scope_id);
    }
}

/// First `limit` characters, never splitting a UTF-8 scalar.
pub fn head_preview(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// Last `limit` characters, never splitting a UTF-8 scalar.
pub fn tail_preview(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    text.chars().skip(count - limit).collect()
}

/// Number of logical lines in the full spilled text.
pub fn total_lines(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count()
    }
}

/// True when `path` exists and canonicalizes inside the spill root.
pub fn is_inside_spill_root(path: &Path) -> bool {
    let root = spill_root();
    let Ok(canonical_root) = root.canonicalize() else {
        return false;
    };
    let Ok(canonical_path) = path.canonicalize() else {
        return false;
    };
    canonical_path.starts_with(&canonical_root)
}
