//! Cleanup guards, dead-instance sweeps and startup pruning for server temp state.

use fnscope_agent::temp_owner;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Root folder for per-scope OpenCode sidecar temp state.
pub(crate) const OPENCODE_TEMP_DIR: &str = "fnscope-opencode";
/// Root folder for per-engine external adapter temp state.
pub(crate) const ENGINE_TEMP_DIR: &str = "fnscope-engines";

/// Removes a temp directory on drop unless disarmed.
pub(crate) struct DirCleanupGuard {
    /// Directory created for one spawn attempt.
    path: PathBuf,
    /// False after ownership transfers to the live sidecar.
    armed: bool,
}

impl DirCleanupGuard {
    /// Arms cleanup for one newly created directory.
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    /// Transfers directory ownership to the caller so drop leaves it intact.
    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for DirCleanupGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Removes stale per-scope OpenCode temp directories older than `max_age`.
pub fn prune_stale(max_age: Duration) -> usize {
    prune_stale_in(&env::temp_dir().join(OPENCODE_TEMP_DIR), max_age)
}

/// Testable variant of [`prune_stale`] rooted at an explicit temp directory.
pub fn prune_stale_in(root: &Path, max_age: Duration) -> usize {
    let mut removed = 0usize;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or_default();
        if age >= max_age && fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Sweeps sidecar and external-engine temp dirs owned by dead processes.
pub(crate) fn sweep_dead_temp_dirs() -> usize {
    sweep_dead_temp_dirs_in(&env::temp_dir(), temp_owner::process_alive)
}

/// Testable dead-owner sweep rooted at an explicit temp directory.
pub(crate) fn sweep_dead_temp_dirs_in(temp: &Path, alive: impl Fn(u32) -> bool + Copy) -> usize {
    let opencode = temp_owner::sweep_dead_at(&temp.join(OPENCODE_TEMP_DIR), 1, alive);
    let engines = temp_owner::sweep_dead_at(&temp.join(ENGINE_TEMP_DIR), 2, alive);
    opencode + engines
}

/// One startup pass: dead-instance sweeps, legacy age cleanup and cache bounds.
pub(crate) fn startup_sweep() {
    let stale = fnscope_agent::spill::STALE_AFTER;
    let _ = fnscope_agent::spill::sweep_dead_instances();
    let _ = sweep_dead_temp_dirs();
    let _ = fnscope_agent::spill::cleanup_stale(stale);
    let _ = prune_stale(stale);
    let _ = crate::agent::engine::prune_stale_engines(stale);
    let _ = crate::runner::prune_runner_caches();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        env::temp_dir().join(format!(
            "fnscope-temp-dirs-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn guard_removes_dir_until_disarmed() {
        let root = unique_root("guard");
        let armed = root.join("armed");
        fs::create_dir_all(&armed).expect("armed dir");
        fs::write(armed.join("opencode.json"), "{}").expect("config");
        drop(DirCleanupGuard::new(armed.clone()));
        assert!(!armed.exists());

        let kept = root.join("kept");
        fs::create_dir_all(&kept).expect("kept dir");
        let mut guard = DirCleanupGuard::new(kept.clone());
        guard.disarm();
        drop(guard);
        assert!(kept.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dead_owner_sweep_cleans_sidecar_and_engine_temp_dirs() {
        let root = unique_root("sweep");
        let dead_opencode = root.join(OPENCODE_TEMP_DIR).join("dead-scope");
        let live_opencode = root.join(OPENCODE_TEMP_DIR).join("live-scope");
        let dead_engine = root
            .join(ENGINE_TEMP_DIR)
            .join("codex")
            .join("dead-project");
        let live_engine = root
            .join(ENGINE_TEMP_DIR)
            .join("codex")
            .join("live-project");
        for dir in [&dead_opencode, &live_opencode, &dead_engine, &live_engine] {
            fs::create_dir_all(dir).expect("temp dir");
        }
        for dir in [&dead_opencode, &dead_engine] {
            fs::write(dir.join(temp_owner::OWNER_MARKER), "4000000").expect("dead owner");
        }
        for dir in [&live_opencode, &live_engine] {
            temp_owner::write_owner(dir).expect("live owner");
        }
        let removed = sweep_dead_temp_dirs_in(&root, |pid| pid == std::process::id());
        assert_eq!(removed, 2);
        assert!(!dead_opencode.exists());
        assert!(!dead_engine.exists());
        assert!(live_opencode.exists());
        assert!(live_engine.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
