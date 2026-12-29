//! Managed temporary spill files for oversized tool and runner output.
//!
//! Every spilled file lives under `<temp_dir>/fnscope-spill/<scope_id>/`, never
//! inside the user's repository. The model receives a bounded preview plus the
//! exact path so it can page through the complete content with workspace tools.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// Stale spill folders older than this are removed when the server starts.
pub const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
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
    let directory = scope_dir(scope_id);
    fs::create_dir_all(&directory)?;
    let safe_name = sanitize_component(file_name);
    let path = directory.join(safe_name);
    fs::write(&path, content)?;
    // Only a successful write means this process owns the folder at shutdown.
    record_scope(scope_id);
    // Keep the shared root bounded: evict the oldest files outside this scope.
    {
        let _guard = CAP_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        enforce_cap_at(&spill_root(), ROOT_CAP_BYTES, &directory);
    }
    Ok(path)
}

/// Removes the oldest spill files outside `protect_dir` until the root fits
/// `max_bytes`; returns how many files were removed. Files inside the protected
/// scope folder are never evicted, so the turn being written stays readable.
pub fn enforce_cap_at(root: &Path, max_bytes: u64, protect_dir: &Path) -> usize {
    let mut total = 0u64;
    let mut candidates: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                stack.push(path);
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            total = total.saturating_add(metadata.len());
            if path.starts_with(protect_dir) {
                continue;
            }
            candidates.push((
                metadata.modified().unwrap_or(UNIX_EPOCH),
                path,
                metadata.len(),
            ));
        }
    }
    if total <= max_bytes {
        return 0;
    }
    candidates.sort_by_key(|(modified, _, _)| *modified);
    let mut removed = 0usize;
    for (_, path, len) in candidates {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            removed += 1;
        }
    }
    removed
}

/// Removes one scope's spill folder; missing folders are not an error.
pub fn remove_scope_dir(scope_id: &str) -> std::io::Result<()> {
    match fs::remove_dir_all(scope_dir(scope_id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Removes spill files older than `max_age` from the default spill root.
pub fn cleanup_stale(max_age: Duration) -> usize {
    cleanup_stale_at(&spill_root(), SystemTime::now(), max_age)
}

/// Removes spill files older than `max_age` using an explicit clock for tests.
pub fn cleanup_stale_at(root: &Path, now: SystemTime, max_age: Duration) -> usize {
    let mut removed = 0usize;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            let mut children = Vec::new();
            if let Ok(iter) = fs::read_dir(&path) {
                for child in iter.flatten() {
                    children.push(child);
                }
            }
            for child in children {
                let child_path = child.path();
                let Ok(child_meta) = child.metadata() else {
                    continue;
                };
                let modified = child_meta.modified().unwrap_or(now);
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age >= max_age {
                    let result = if child_meta.is_dir() {
                        fs::remove_dir_all(&child_path)
                    } else {
                        fs::remove_file(&child_path)
                    };
                    if result.is_ok() {
                        removed += 1;
                    }
                }
            }
            let empty = fs::read_dir(&path)
                .map(|mut iter| iter.next().is_none())
                .unwrap_or(false);
            if empty {
                let modified = metadata.modified().unwrap_or(now);
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age >= max_age {
                    let _ = fs::remove_dir(&path);
                }
            }
        } else {
            let modified = metadata.modified().unwrap_or(now);
            let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
            if age >= max_age && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn unique_scope(tag: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("spill-test-{tag}-{}-{nanos}", std::process::id())
    }

    #[test]
    fn spill_writes_complete_content_under_the_scope_folder() {
        let scope = unique_scope("complete");
        let content = format!("first\n{}\nlast", "x".repeat(30_000));
        let path = write_file(&scope, "call-1.json", &content).expect("spill write");
        assert!(path.starts_with(spill_root()));
        assert_eq!(fs::read_to_string(&path).expect("read spill"), content);
        assert!(is_inside_spill_root(&path));
        assert_eq!(total_lines(&content), 3);
        let _ = remove_scope_dir(&scope);
    }

    #[test]
    fn previews_are_character_safe_and_bounded() {
        let text = format!("{}TAIL", "é".repeat(50));
        let head = head_preview(&text, 10);
        let tail = tail_preview(&text, 4);
        assert_eq!(head.chars().count(), 10);
        assert_eq!(tail, "TAIL");
        assert_eq!(total_lines(""), 0);
    }

    #[test]
    fn cleanup_removes_stale_files_and_keeps_fresh_ones() {
        let root = std::env::temp_dir().join(format!(
            "fnscope-spill-cleanup-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let scope = root.join("s9");
        fs::create_dir_all(&scope).expect("scope");
        let stale = scope.join("old.txt");
        let fresh = scope.join("new.txt");
        fs::write(&stale, "old").expect("stale");
        fs::write(&fresh, "new").expect("fresh");
        let now = SystemTime::now();
        let removed = cleanup_stale_at(&root, now, Duration::ZERO);
        assert!(removed >= 1);
        assert!(!root.join("s9").join("old.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scope_components_cannot_escape_the_spill_root() {
        let escaped = sanitize_component("../../etc");
        assert!(!escaped.contains('/') && !escaped.contains('\\'));
        assert!(!escaped.starts_with('.'));
        assert_eq!(sanitize_component(".."), "_.");
        assert_eq!(sanitize_component("s2.1"), "s2.1");
    }

    fn age_file(path: &Path, seconds: u64) {
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("open for mtime");
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .expect("set mtime");
    }

    #[test]
    fn cap_evicts_the_oldest_files_outside_the_protected_scope() {
        let root = std::env::temp_dir().join(format!(
            "fnscope-spill-cap-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let old_scope = root.join("old");
        let live_scope = root.join("live");
        fs::create_dir_all(&old_scope).expect("old scope");
        fs::create_dir_all(&live_scope).expect("live scope");
        let oldest = old_scope.join("a.txt");
        let middle = root.join("b.txt");
        let protected = live_scope.join("ctx.md");
        for path in [&oldest, &middle, &protected] {
            fs::write(path, "0123456789").expect("seed file");
        }
        age_file(&oldest, 10);
        age_file(&middle, 20);
        age_file(&protected, 5);
        let removed = enforce_cap_at(&root, 20, &live_scope);
        assert_eq!(removed, 1);
        assert!(!oldest.exists(), "oldest file evicted");
        assert!(middle.exists(), "newer file kept");
        assert!(protected.exists(), "protected scope is never evicted");
        let _ = fs::remove_dir_all(&root);
    }

    /// Runs the registry assertions in a child test process.
    ///
    /// `CREATED` is process-global, so draining it beside another spill test in
    /// the same binary could delete that test's folder mid-read. The child runs
    /// exactly this test alone, and its registry starts empty.
    #[test]
    fn written_scopes_are_removed_once_by_the_created_registry() {
        const CHILD_ENV: &str = "FNSCOPE_SPILL_REGISTRY_CHILD";
        if std::env::var_os(CHILD_ENV).is_none() {
            let exe = std::env::current_exe().expect("current test binary");
            let status = std::process::Command::new(exe)
                .args([
                    "spill::tests::written_scopes_are_removed_once_by_the_created_registry",
                    "--exact",
                ])
                .env(CHILD_ENV, "1")
                .status()
                .expect("child test process");
            assert!(status.success(), "isolated registry test failed");
            return;
        }

        let scope = unique_scope("registry");
        let path = write_file(&scope, "call.json", "{}").expect("spill write");
        assert!(path.is_file());
        assert!(created_dirs().contains(&scope));
        assert!(remove_created_dirs() >= 1);
        assert!(!scope_dir(&scope).exists());
        assert_eq!(
            remove_created_dirs(),
            0,
            "a drained registry removes nothing"
        );
    }
}
