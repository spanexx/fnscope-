//! Ownership markers for files fnscope writes inside a project's `.agents/` tree.
//!
//! A marker stores the FNV-1a digest of the file fnscope last wrote. A later
//! sync may rewrite or delete that file only when the digest still matches, so
//! user-authored goals and skills are never clobbered or removed.

use std::fs;
use std::path::{Path, PathBuf};

/// Hidden file beside a managed goal/skill file carrying the last written digest.
const OWNER_MARKER: &str = ".fnscope-owner";
/// Hidden file beside a user-owned file dismissed via fnscope (prevents re-adoption).
const IGNORE_MARKER: &str = ".fnscope-ignored";

/// Stable FNV-1a hex digest used to prove fnscope wrote the current file content.
pub(crate) fn content_fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Path of the ownership marker stored beside `file_name` in `directory`.
pub(crate) fn owner_marker_path(directory: &Path) -> PathBuf {
    directory.join(OWNER_MARKER)
}

/// Records that fnscope wrote `file_name` with the given content fingerprint.
pub(crate) fn mark_file_owned(
    directory: &Path,
    file_name: &str,
    content: &str,
) -> anyhow::Result<()> {
    fs::write(owner_marker_path(directory), content_fingerprint(content)).map_err(|error| {
        anyhow::anyhow!(
            "writing ownership marker for {file_name} in {}: {error}",
            directory.display()
        )
    })
}

/// True when the marker in `directory` proves fnscope wrote the current content.
pub(crate) fn file_is_owned(directory: &Path, file_name: &str) -> bool {
    let Ok(current) = fs::read_to_string(directory.join(file_name)) else {
        return false;
    };
    let Ok(marker) = fs::read_to_string(owner_marker_path(directory)) else {
        return false;
    };
    marker.trim() == content_fingerprint(&current)
}

/// Removes an ownership marker after a managed file is deleted.
pub(crate) fn clear_owner_marker(directory: &Path) {
    let _ = fs::remove_file(owner_marker_path(directory));
}

/// Path of the dismissal marker stored beside `file_name` in `directory`.
fn ignore_marker_path(directory: &Path) -> PathBuf {
    directory.join(IGNORE_MARKER)
}

/// Records that the user dismissed an adopted file with this content fingerprint.
pub(crate) fn mark_file_ignored(directory: &Path, content: &str) -> anyhow::Result<()> {
    fs::write(ignore_marker_path(directory), content_fingerprint(content)).map_err(|error| {
        anyhow::anyhow!(
            "writing dismissal marker in {}: {error}",
            directory.display()
        )
    })
}

/// True when the file was dismissed and its content has not changed since.
pub(crate) fn file_is_ignored(directory: &Path, file_name: &str) -> bool {
    let Ok(current) = fs::read_to_string(directory.join(file_name)) else {
        return false;
    };
    let Ok(marker) = fs::read_to_string(ignore_marker_path(directory)) else {
        return false;
    };
    marker.trim() == content_fingerprint(&current)
}

/// Clears a dismissal marker when fnscope writes or takes over the file.
pub(crate) fn clear_ignore_marker(directory: &Path) {
    let _ = fs::remove_file(ignore_marker_path(directory));
}
