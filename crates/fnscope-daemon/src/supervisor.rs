//! Child-process ownership and bounded shutdown for daemon-managed helpers.

use std::process::Child;
use std::sync::Mutex;

/// Public snapshot of one supervised child.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupervisedChild {
    /// Role label such as `opencode` or `helper`.
    pub label: String,
    /// Operating-system process id.
    pub pid: u32,
    /// Last known health state.
    pub health: String,
    /// Number of bounded restarts performed.
    pub restarts: u32,
}

struct TrackedChild {
    snapshot: SupervisedChild,
    child: Child,
}

/// Tracks daemon-owned child processes and terminates them on shutdown.
pub struct DaemonSupervisor {
    children: Mutex<Vec<TrackedChild>>,
}

impl DaemonSupervisor {
    /// Creates an empty supervisor.
    pub fn new() -> Self {
        Self {
            children: Mutex::new(Vec::new()),
        }
    }

    /// Registers a spawned child under one role label.
    pub fn register(&self, label: impl Into<String>, child: Child) -> u32 {
        let pid = child.id();
        let label = label.into();
        self.children
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(TrackedChild {
                snapshot: SupervisedChild {
                    label,
                    pid,
                    health: "running".to_owned(),
                    restarts: 0,
                },
                child,
            });
        pid
    }

    /// Returns snapshots of every registered child for status diagnostics.
    pub fn snapshot(&self) -> Vec<SupervisedChild> {
        self.children
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|tracked| tracked.snapshot.clone())
            .collect()
    }

    /// Terminates every registered child process tree within a bounded wait.
    pub fn shutdown_all(&self) {
        let mut children = self
            .children
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for tracked in children.iter_mut() {
            terminate_child_tree(&mut tracked.child);
            tracked.snapshot.health = "stopped".to_owned();
        }
        children.clear();
    }

    /// Evaluates whether a crash loop should restart, with bounded exponential backoff.
    pub fn next_restart_delay_ms(restart: u32) -> Option<u64> {
        if restart >= 5 {
            return None;
        }
        let base = 250u64.saturating_mul(1u64 << restart.min(5));
        Some(base.min(8_000))
    }
}

impl Default for DaemonSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

/// Kills a child and its process tree (Windows cmd shims spawn grandchildren).
fn terminate_child_tree(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    if cfg!(windows) {
        let pid = child.id().to_string();
        let status = std::process::Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .status();
        let _ = status;
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_backoff_is_bounded_and_stops_after_five_attempts() {
        assert_eq!(DaemonSupervisor::next_restart_delay_ms(0), Some(250));
        assert_eq!(DaemonSupervisor::next_restart_delay_ms(4), Some(4_000));
        assert_eq!(DaemonSupervisor::next_restart_delay_ms(5), None);
    }

    #[test]
    fn shutdown_terminates_registered_child_and_clears_snapshot() {
        let supervisor = DaemonSupervisor::new();
        #[cfg(unix)]
        let child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .expect("sleep available");
        #[cfg(windows)]
        let child = std::process::Command::new("cmd")
            .args(["/C", "ping", "-n", "5", "127.0.0.1"])
            .spawn()
            .expect("cmd available");
        let pid = supervisor.register("helper", child);
        assert_eq!(supervisor.snapshot().len(), 1);
        assert_eq!(supervisor.snapshot()[0].pid, pid);
        supervisor.shutdown_all();
        assert!(supervisor.snapshot().is_empty());
    }
}
