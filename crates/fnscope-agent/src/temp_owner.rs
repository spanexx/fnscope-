//! Process-ownership markers for temporary directories.
//!
//! A temp folder records the pid that owns it so a later server startup can
//! remove leftovers from dead instances promptly without waiting for a fixed
//! age threshold.

use std::fs;
use std::io;
use std::path::Path;

/// Marker filename written inside each process-owned temp directory.
pub const OWNER_MARKER: &str = ".owner";

/// Writes the current process id as the owner of `directory`.
pub fn write_owner(directory: &Path) -> io::Result<()> {
    fs::write(directory.join(OWNER_MARKER), std::process::id().to_string())
}

/// Reads the owning process id from a directory marker when present.
pub fn read_owner_pid(directory: &Path) -> Option<u32> {
    let raw = fs::read_to_string(directory.join(OWNER_MARKER)).ok()?;
    raw.trim().parse::<u32>().ok().filter(|pid| *pid > 0)
}

/// True when the OS reports a live process for `pid`.
pub fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    #[cfg(unix)]
    {
        let proc_root = Path::new("/proc");
        if proc_root.is_dir() {
            proc_root.join(pid.to_string()).exists()
        } else {
            std::process::Command::new("kill")
                .arg("-0")
                .arg(pid.to_string())
                .status()
                .map(|status| status.success())
                .unwrap_or(true)
        }
    }
    #[cfg(windows)]
    {
        match std::process::Command::new("tasklist")
            .arg("/FI")
            .arg(format!("PID eq {pid}"))
            .arg("/NH")
            .arg("/FO")
            .arg("CSV")
            .output()
        {
            Ok(output) => String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")),
            Err(_) => true,
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

/// Removes owned directories up to `max_depth` beneath `root` whose owner is dead.
///
/// A directory without an owner marker is treated as a namespace folder and
/// descended into when depth remains; a directory with a live marker is kept.
pub fn sweep_dead_at(root: &Path, max_depth: usize, alive: impl Fn(u32) -> bool + Copy) -> usize {
    if max_depth == 0 {
        return 0;
    }
    sweep_level(root, max_depth, alive)
}

/// Recursive worker for [`sweep_dead_at`].
fn sweep_level(dir: &Path, depth: usize, alive: impl Fn(u32) -> bool + Copy) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Some(pid) = read_owner_pid(&path) {
            if !alive(pid) && fs::remove_dir_all(&path).is_ok() {
                removed += 1;
            }
            continue;
        }
        if depth > 1 {
            removed += sweep_level(&path, depth - 1, alive);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_root(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "fnscope-owner-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn seed_owned(dir: &Path, pid: u32) {
        fs::create_dir_all(dir).expect("seed dir");
        fs::write(dir.join(OWNER_MARKER), pid.to_string()).expect("seed owner");
    }

    #[test]
    fn owner_marker_round_trips_and_self_is_alive() {
        let root = unique_root("marker");
        fs::create_dir_all(&root).expect("root");
        write_owner(&root).expect("write owner");
        assert_eq!(read_owner_pid(&root), Some(std::process::id()));
        assert!(process_alive(std::process::id()));
        assert!(!process_alive(0));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sweep_removes_dead_owned_dirs_and_keeps_live_ones() {
        let root = unique_root("sweep");
        let dead = root.join("dead");
        let live = root.join("live");
        let nested = root.join("engine");
        seed_owned(&dead, 4_000_000);
        seed_owned(&live, 7);
        seed_owned(&nested.join("dead-project"), 4_000_000);
        seed_owned(&nested.join("live-project"), 7);
        let alive = |pid: u32| pid == 7;
        assert_eq!(sweep_dead_at(&root, 2, alive), 2);
        assert!(!dead.exists());
        assert!(live.exists());
        assert!(!nested.join("dead-project").exists());
        assert!(nested.join("live-project").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
