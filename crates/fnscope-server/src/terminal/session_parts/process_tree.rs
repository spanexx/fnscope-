//! Process-tree teardown for one PTY session.

#[cfg(unix)]
use std::time::Duration;

use portable_pty::Child;

use super::core::*;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::Stdio;

impl Session {
    /// Kills the owned process group/tree where the platform allows, then the child.
    pub fn kill(&self) {
        #[cfg(unix)]
        {
            let group = {
                let master = self
                    .master
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                master.process_group_leader()
            };
            if let Some(group) = group {
                // SAFETY: the pid comes from the PTY; a group that already exited
                // returns an error that is intentionally ignored.
                unsafe {
                    libc::killpg(group, libc::SIGKILL);
                }
            }
        }
        let mut child = self
            .child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(child) = child.as_mut() {
            #[cfg(windows)]
            {
                let alive = matches!(child.try_wait(), Ok(None));
                if alive {
                    if let Some(pid) = child.process_id() {
                        let pid = pid.to_string();
                        let mut taskkill = std::process::Command::new("taskkill");
                        taskkill
                            .args(["/PID", &pid, "/T", "/F"])
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .creation_flags(0x0800_0000);
                        let _ = taskkill.status();
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        drop(child);
        #[cfg(unix)]
        wait_for_process_group(self.process_group_id());
        self.mark_exited(-1);
    }

    #[cfg(unix)]
    fn process_group_id(&self) -> Option<i32> {
        let master = self
            .master
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        master.process_group_leader()
    }
}

/// Waits briefly so a killed group is gone before a caller probes the process.
#[cfg(unix)]
fn wait_for_process_group(group: Option<i32>) {
    let Some(group) = group else {
        return;
    };
    let deadline = std::time::Instant::now() + Duration::from_millis(400);
    while std::time::Instant::now() < deadline {
        // SAFETY: signal 0 only probes whether any process still exists in the group.
        let alive = unsafe { libc::killpg(group, 0) } == 0;
        if !alive {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
