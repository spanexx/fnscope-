//! One-command terminal runner for the desktop shell.
//!
//! A full PTY would buy prompts and streaming, but the locked scope allows a
//! command runner. Each Enter executes one bounded shell command in the active
//! workspace directory and returns the captured output; only `cd` is interpreted
//! so the session directory can change without keeping a shell alive.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Longest command run before the runner kills the process tree.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Result returned to the terminal panel.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalResult {
    /// Combined stdout and stderr, trimmed of trailing newlines.
    pub output: String,
    /// Session directory after a successful `cd`, otherwise unchanged.
    pub cwd: String,
    /// Process exit code, or -1 for a spawn error or timeout.
    pub code: i32,
    /// True when a successful `fnscope scan|open` changed the store.
    pub invalidate: bool,
}

/// Runs one command; never panics on a bad shell or a missing directory.
pub fn run(command: &str, cwd: Option<&str>) -> TerminalResult {
    let base = cwd
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return TerminalResult {
            output: String::new(),
            cwd: display(&base),
            code: 0,
            invalidate: false,
        };
    }

    if let Some(target) = cd_target(trimmed, &base) {
        return match std::fs::canonicalize(&target) {
            Ok(next) if next.is_dir() => TerminalResult {
                output: String::new(),
                cwd: display(&next),
                code: 0,
                invalidate: false,
            },
            _ => TerminalResult {
                output: format!("cd: no such directory: {}", target.display()),
                cwd: display(&base),
                code: 1,
                invalidate: false,
            },
        };
    }

    let invalidate = is_workspace_command(trimmed);
    match spawn(trimmed, &base) {
        Ok(result) => TerminalResult {
            invalidate: invalidate && result.code == 0,
            ..result
        },
        Err(message) => TerminalResult {
            output: message,
            cwd: display(&base),
            code: -1,
            invalidate: false,
        },
    }
}

/// Builds and bounds one shell invocation, returning combined output.
fn spawn(command: &str, cwd: &Path) -> Result<TerminalResult, String> {
    let mut child = shell(command)
        .current_dir(cwd)
        .env("FNSCOPE_NO_OPEN", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start the shell: {error}"))?;

    let (sender, receiver) = mpsc::channel::<(bool, String)>();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Some(mut stream) = stdout {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            let _ = sender.send((false, text));
        });
    }
    if let Some(mut stream) = stderr {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            let _ = sender.send((true, text));
        });
    }
    drop(sender);

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => return Err(format!("could not wait for the command: {error}")),
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };

    let mut stdout_text = String::new();
    let mut stderr_text = String::new();
    for _ in 0..2 {
        match receiver.recv_timeout(Duration::from_secs(2)) {
            Ok((true, text)) => stderr_text.push_str(&text),
            Ok((false, text)) => stdout_text.push_str(&text),
            Err(_) => break,
        }
    }

    let mut output = stdout_text;
    if !stderr_text.trim().is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&stderr_text);
    }
    let output = output.trim_end_matches(['\n', '\r']).to_owned();
    if timed_out {
        return Ok(TerminalResult {
            output: if output.is_empty() {
                format!("[command timed out after {}s]", TIMEOUT.as_secs())
            } else {
                format!("{output}\n[command timed out after {}s]", TIMEOUT.as_secs())
            },
            cwd: display(cwd),
            code: -1,
            invalidate: false,
        });
    }

    Ok(TerminalResult {
        output,
        cwd: display(cwd),
        code: status.and_then(|status| status.code()).unwrap_or(-1),
        invalidate: false,
    })
}

/// Platform shell used for one command; the output is captured, not streamed.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("powershell");
    shell.args(["-NoLogo", "-NoProfile", "-Command", command]);
    shell
}

/// Platform shell used for one command; the output is captured, not streamed.
#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("bash");
    shell.args(["-lc", command]);
    shell
}

/// Interprets a simple `cd <path>` so the session directory survives commands.
fn cd_target(command: &str, base: &Path) -> Option<PathBuf> {
    let rest = command.strip_prefix("cd")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    if rest.contains("&&")
        || rest.contains("||")
        || rest.contains(';')
        || rest.contains('|')
        || rest.contains("$(")
    {
        return None;
    }
    if rest.is_empty() || rest == "~" {
        return home_dir();
    }
    let path = if rest.len() >= 2
        && ((rest.starts_with('"') && rest.ends_with('"'))
            || (rest.starts_with('\'') && rest.ends_with('\'')))
    {
        &rest[1..rest.len() - 1]
    } else {
        rest
    };
    let expanded = match path.strip_prefix("~/") {
        Some(tail) => home_dir()?.join(tail),
        None => PathBuf::from(path),
    };
    Some(if expanded.is_absolute() {
        expanded
    } else {
        base.join(expanded)
    })
}

/// The user's home directory, used by `cd` and `cd ~`.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// True when the command invokes `fnscope scan` or `fnscope open`.
fn is_workspace_command(command: &str) -> bool {
    let tokens = tokens(command);
    let Some(first) = tokens.first() else {
        return false;
    };
    let name = Path::new(first)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    if !name.eq_ignore_ascii_case("fnscope") {
        return false;
    }
    tokens[1..]
        .iter()
        .any(|argument| argument == "scan" || argument == "open")
}

/// Small quote-aware tokenizer; enough to recognise the executable and verb.
fn tokens(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in command.chars() {
        match quote {
            Some(active) if character == active => quote = None,
            Some(_) => current.push(character),
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Lossy display used by the terminal prompt.
fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_scan_and_open_commands() {
        assert!(is_workspace_command("fnscope scan ."));
        assert!(is_workspace_command("./target/release/fnscope open src"));
        assert!(is_workspace_command("fnscope.exe scan ."));
        assert!(!is_workspace_command("fnscope --help"));
        assert!(!is_workspace_command("echo fnscope scan ."));
    }

    #[test]
    fn cd_resolves_relative_and_quoted_paths() {
        let base = Path::new("/workspace/app");
        assert_eq!(cd_target("cd src", base), Some(base.join("src")));
        assert_eq!(
            cd_target("cd \"my folder\"", base),
            Some(base.join("my folder"))
        );
        assert_eq!(cd_target("cd ..", base), Some(base.join("..")));
        let absolute = std::env::temp_dir();
        let quoted = format!("cd \"{}\"", absolute.display());
        assert_eq!(cd_target(&quoted, base), Some(absolute));
        assert!(cd_target("cd src && ls", base).is_none());
        assert!(cd_target("cdrom", base).is_none());
    }

    #[test]
    fn tokenizer_keeps_quoted_arguments_together() {
        assert_eq!(
            tokens("fnscope scan \"my folder\""),
            vec!["fnscope", "scan", "my folder"]
        );
    }
}
