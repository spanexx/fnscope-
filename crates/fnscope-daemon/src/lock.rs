//! Singleton lock for one daemon data directory.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Live-process lock file removed on graceful shutdown.
#[derive(Debug)]
pub(crate) struct DaemonLock {
    path: PathBuf,
    pid: u32,
}

impl DaemonLock {
    /// Acquires the lock, replacing a stale file whose recorded process is dead.
    pub(crate) fn acquire(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut file) => {
                    let pid = std::process::id();
                    write!(file, "{pid}\n")?;
                    file.sync_all()?;
                    return Ok(Self {
                        path: path.to_path_buf(),
                        pid,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let owner = read_lock_pid(path).unwrap_or(0);
                    if owner != 0 && process_alive(owner) {
                        anyhow::bail!(
                            "daemon lock {} is held by live process {owner}",
                            path.display()
                        );
                    }
                    if attempt == 0 {
                        let _ = std::fs::remove_file(path);
                        continue;
                    }
                    return Err(error)
                        .with_context(|| format!("acquiring daemon lock {}", path.display()));
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("acquiring daemon lock {}", path.display()));
                }
            }
        }
        anyhow::bail!("could not acquire daemon lock {}", path.display())
    }
}

impl Drop for DaemonLock {
    fn drop(&mut self) {
        if read_lock_pid(&self.path) == Some(self.pid) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Reads the pid recorded in a lock file.
fn read_lock_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Reports whether a process id currently exists on this OS.
pub(crate) fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        let result = unsafe { libc::kill(pid, 0) };
        if result == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        let filter = format!("PID eq {pid}");
        std::process::Command::new("tasklist")
            .args(["/FI", &filter, "/NH"])
            .output()
            .map(|output| {
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout)
                        .split_whitespace()
                        .any(|part| part == pid.to_string())
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "fnscope-daemon-lock-{label}-{}-{nanos}.lock",
            std::process::id()
        ))
    }

    #[test]
    fn second_acquire_rejects_live_owner_and_drop_releases() {
        let path = temp_path("live");
        let lock = DaemonLock::acquire(&path).expect("first lock");
        let error = DaemonLock::acquire(&path).expect_err("second lock must fail");
        assert!(error.to_string().contains("live process"));
        drop(lock);
        assert!(!path.exists());
    }

    #[test]
    fn stale_lock_for_dead_process_is_replaced() {
        let path = temp_path("stale");
        std::fs::write(&path, "4294967295\n").expect("write stale lock");
        let lock = DaemonLock::acquire(&path).expect("stale lock must be replaced");
        drop(lock);
        assert!(!path.exists());
    }
}
