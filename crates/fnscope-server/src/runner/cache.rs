//! Bounded startup and post-invocation cleanup for runner toolchain caches.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Temp folder names used by the Rust and fallback Go caches.
pub(crate) const RUNNER_CACHE_DIRS: [&str; 2] = ["fnscope-rust-target", "fnscope-go-cache"];
/// Maximum combined size of the runner caches in the temp directory.
pub(crate) const RUNNER_CACHE_CAP_BYTES: u64 = 512 * 1024 * 1024;
/// Entries older than this are pruned even below the size cap.
pub(crate) const RUNNER_CACHE_STALE_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Prunes the default temp runner caches with production size and age bounds.
pub(crate) fn prune_runner_caches() -> usize {
    prune_runner_caches_at(
        &std::env::temp_dir(),
        SystemTime::now(),
        RUNNER_CACHE_CAP_BYTES,
        RUNNER_CACHE_STALE_AFTER,
    )
}

/// Prunes runner cache files older than `max_age` and then evicts oldest
/// remaining files until both caches together fit `max_bytes`.
pub(crate) fn prune_runner_caches_at(
    temp: &Path,
    now: SystemTime,
    max_bytes: u64,
    max_age: Duration,
) -> usize {
    let mut files: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
    for name in RUNNER_CACHE_DIRS {
        let root = temp.join(name);
        if !root.is_dir() {
            continue;
        }
        collect_files(&root, &mut files);
    }
    let mut removed = 0usize;
    let mut kept: Vec<(SystemTime, PathBuf, u64)> = Vec::with_capacity(files.len());
    for (modified, path, len) in files {
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age >= max_age && fs::remove_file(&path).is_ok() {
            removed += 1;
        } else {
            kept.push((modified, path, len));
        }
    }
    let mut total: u64 = kept.iter().map(|(_, _, len)| *len).sum();
    if total > max_bytes {
        kept.sort_by_key(|(modified, _, _)| *modified);
        for (_, path, len) in kept {
            if total <= max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
                removed += 1;
            }
        }
    }
    removed
}

/// Collects every file under `root` with its mtime and byte length.
fn collect_files(root: &Path, out: &mut Vec<(SystemTime, PathBuf, u64)>) {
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
            } else if metadata.is_file() {
                out.push((
                    metadata.modified().unwrap_or(UNIX_EPOCH),
                    path,
                    metadata.len(),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "fnscope-runner-cache-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn seed(path: &Path, bytes: usize, at: SystemTime) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("cache dir");
        }
        fs::write(path, vec![b'x'; bytes]).expect("cache file");
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("open cache file");
        file.set_modified(at).expect("cache mtime");
    }

    #[test]
    fn prune_caps_size_and_removes_stale_runner_cache_files() {
        let root = unique_temp("prune");
        let now = SystemTime::now();
        let rust_old = root.join("fnscope-rust-target/debug/old.rlib");
        let rust_new = root.join("fnscope-rust-target/debug/new.rlib");
        let go_old = root.join("fnscope-go-cache/00/old-a");
        let go_new = root.join("fnscope-go-cache/01/new-b");
        seed(&rust_old, 10, now - Duration::from_secs(10));
        seed(&rust_new, 10, now - Duration::from_secs(5));
        seed(&go_old, 10, now - Duration::from_secs(20));
        seed(&go_new, 10, now - Duration::from_secs(1));
        let removed = prune_runner_caches_at(&root, now, 25, Duration::from_secs(15));
        assert_eq!(removed, 2, "stale go file plus one size eviction");
        assert!(!go_old.exists());
        assert!(!rust_old.exists());
        assert!(rust_new.exists());
        assert!(go_new.exists(), "newest file kept under the size cap");
        let kept_bytes: u64 = [&rust_old, &rust_new, &go_old, &go_new]
            .into_iter()
            .filter(|path| path.is_file())
            .map(|path| fs::metadata(path).map(|meta| meta.len()).unwrap_or(0))
            .sum();
        assert!(kept_bytes <= 25, "remaining cache bytes stay within cap");
        let _ = fs::remove_dir_all(&root);
    }
}
