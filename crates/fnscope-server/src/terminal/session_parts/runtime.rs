use std::{
    env,
    io::{Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};

use super::super::ansi::AnsiBuffer;

use super::core::*;
use super::helpers::*;

/// Picks the shell and builds the command form for the platform.
pub(super) fn shell_invocation(command: Option<&str>) -> (String, Vec<String>) {
    let program = env::var("FNSCOPE_TERMINAL_SHELL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(default_shell);
    let family = shell_family(&program);
    let args = match (command, family) {
        (None, ShellFamily::PowerShell) => vec!["-NoLogo".to_owned()],
        (None, _) => Vec::new(),
        (Some(command), ShellFamily::PowerShell) => {
            vec![
                "-NoLogo".to_owned(),
                "-NoProfile".to_owned(),
                "-Command".to_owned(),
                command.to_owned(),
            ]
        }
        (Some(command), ShellFamily::Cmd) => vec!["/C".to_owned(), command.to_owned()],
        (Some(command), ShellFamily::Posix) => vec!["-lc".to_owned(), command.to_owned()],
    };
    (program, args)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ShellFamily {
    PowerShell,
    Cmd,
    Posix,
}

pub(super) fn shell_family(program: &str) -> ShellFamily {
    let name = Path::new(program)
        .file_stem()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.contains("powershell") || name == "pwsh" {
        ShellFamily::PowerShell
    } else if name == "cmd" {
        ShellFamily::Cmd
    } else {
        ShellFamily::Posix
    }
}

pub(super) fn default_shell() -> String {
    if cfg!(windows) {
        "powershell.exe".to_owned()
    } else {
        env::var("SHELL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "/bin/sh".to_owned())
    }
}

pub(super) fn clip_title(command: &str) -> String {
    let first = command.lines().next().unwrap_or(command).trim();
    first.chars().take(48).collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_name(prefix: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("fnscope-{prefix}-{}-{nanos}", std::process::id())
    }

    fn request(command: &str, cwd: Option<String>) -> CreateRequest {
        CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some(command.to_owned()),
            cwd,
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        }
    }

    #[test]
    fn spawn_rejects_a_cwd_that_is_a_file() {
        let dir = std::env::temp_dir().join(unique_name("terminal-cwd-file"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("not-a-directory.txt");
        std::fs::write(&file, b"plain file").expect("temp file");
        let error = match Session::spawn(
            "term-cwd-file".to_owned(),
            &request("printf ok", Some(file.to_string_lossy().into_owned())),
        ) {
            Ok(_) => panic!("a file must not be accepted as cwd"),
            Err(error) => error,
        };
        assert!(error.contains("not a directory"), "error: {error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spawn_rejects_a_cwd_that_does_not_exist() {
        let missing = std::env::temp_dir().join(unique_name("terminal-cwd-missing"));
        let error = match Session::spawn(
            "term-cwd-missing".to_owned(),
            &request("printf ok", Some(missing.to_string_lossy().into_owned())),
        ) {
            Ok(_) => panic!("a missing path must not be accepted as cwd"),
            Err(error) => error,
        };
        assert!(error.contains("not a directory"), "error: {error}");
    }

    #[test]
    fn spawn_accepts_a_real_directory_cwd() {
        let dir = std::env::temp_dir().join(unique_name("terminal-cwd-dir"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let session = Session::spawn(
            "term-cwd-dir".to_owned(),
            &request("printf cwd-ok", Some(dir.to_string_lossy().into_owned())),
        )
        .expect("a directory is a valid cwd");
        session.kill();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ConPTY with `INHERIT_CURSOR` stalls until the host answers `ESC[6n`;
    /// a blank tab is the visible symptom, so fail loudly if no bytes arrive.
    #[cfg(windows)]
    #[test]
    fn windows_shell_produces_output_without_a_cursor_stall() {
        let session = Session::spawn(
            "term-windows-prompt".to_owned(),
            &CreateRequest {
                owner: "user".to_owned(),
                title: None,
                command: None,
                cwd: None,
                scope_id: None,
                rows: Some(24),
                cols: Some(80),
            },
        )
        .expect("a Windows shell starts");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut tail = String::new();
        while Instant::now() < deadline {
            tail = session.tail(40);
            if !tail.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        session.kill();
        assert!(
            !tail.is_empty(),
            "the Windows shell produced no output; the ConPTY cursor handshake stalled"
        );
    }
}
