//! Spill eviction, stale sweeps and ownership-based dead-instance cleanup.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{lock_created, scope_dir, spill_root};
use crate::temp_owner;

/// Stale spill folders older than this are removed when the server starts.
pub const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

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
            if !metadata.is_file() || is_owner_marker(&path) {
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
    evict_until_under(total, max_bytes, candidates)
}

/// Removes the oldest files inside one active scope folder until it fits
/// `max_bytes`, protecting only the file just written; returns files removed.
pub fn enforce_scope_cap_at(scope_dir: &Path, max_bytes: u64, protect_file: &Path) -> usize {
    let Ok(entries) = fs::read_dir(scope_dir) else {
        return 0;
    };
    let mut total = 0u64;
    let mut candidates: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() || is_owner_marker(&path) {
            continue;
        }
        total = total.saturating_add(metadata.len());
        if path == protect_file {
            continue;
        }
        candidates.push((
            metadata.modified().unwrap_or(UNIX_EPOCH),
            path,
            metadata.len(),
        ));
    }
    evict_until_under(total, max_bytes, candidates)
}

/// Removes oldest candidate files until `total` fits `max_bytes`.
fn evict_until_under(
    mut total: u64,
    max_bytes: u64,
    mut candidates: Vec<(SystemTime, PathBuf, u64)>,
) -> usize {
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

/// True when `path` is the hidden process-ownership marker.
fn is_owner_marker(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == temp_owner::OWNER_MARKER)
}

/// Removes one scope's spill folder; missing folders are not an error.
pub fn remove_scope_dir(scope_id: &str) -> std::io::Result<()> {
    match fs::remove_dir_all(scope_dir(scope_id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Removes one turn-owned scope folder and forgets its shutdown registry entry.
pub fn cleanup_turn(scope_id: &str) -> bool {
    let directory = scope_dir(scope_id);
    let existed = directory.exists();
    if existed && remove_scope_dir(scope_id).is_err() {
        return false;
    }
    lock_created().remove(scope_id);
    existed
}

/// Removes spill files older than `max_age` from the default spill root.
pub fn cleanup_stale(max_age: Duration) -> usize {
    cleanup_stale_at(&spill_root(), SystemTime::now(), max_age)
}

/// Removes spill files older than `max_age` using an explicit clock for tests.
pub fn cleanup_stale_at(root: &Path, now: SystemTime, max_age: Duration) -> usize {
    cleanup_expired_at(root, now, max_age)
}

/// Removes turn-owned spill entries older than `ttl` from the default root.
pub fn cleanup_expired(ttl: Duration) -> usize {
    cleanup_expired_at(&spill_root(), SystemTime::now(), ttl)
}

/// Removes spill entries older than `ttl` using an explicit clock for tests.
pub fn cleanup_expired_at(root: &Path, now: SystemTime, ttl: Duration) -> usize {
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
            let mut remaining = 0usize;
            for child in children {
                let child_path = child.path();
                if is_owner_marker(&child_path) {
                    continue;
                }
                let Ok(child_meta) = child.metadata() else {
                    continue;
                };
                let modified = child_meta.modified().unwrap_or(now);
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age >= ttl {
                    let result = if child_meta.is_dir() {
                        fs::remove_dir_all(&child_path)
                    } else {
                        fs::remove_file(&child_path)
                    };
                    if result.is_ok() {
                        removed += 1;
                    } else {
                        remaining += 1;
                    }
                } else {
                    remaining += 1;
                }
            }
            if remaining == 0 {
                let modified = metadata.modified().unwrap_or(now);
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age >= ttl {
                    let _ = fs::remove_dir_all(&path);
                }
            }
        } else if !is_owner_marker(&path) {
            let modified = metadata.modified().unwrap_or(now);
            let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
            if age >= ttl && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// Sweeps default spill folders whose owner process is no longer alive.
pub fn sweep_dead_instances() -> usize {
    sweep_dead_at(&spill_root(), temp_owner::process_alive)
}

/// Removes dead-owner scope folders under `root` using an explicit liveness check.
pub fn sweep_dead_at(root: &Path, alive: impl Fn(u32) -> bool + Copy) -> usize {
    temp_owner::sweep_dead_at(root, 1, alive)
}
