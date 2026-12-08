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
/// Per-stream output ceiling; the UI shows a truncation notice past this.
const MAX_OUTPUT_BYTES: usize = 256 * 1024;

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
    /// True when one of the streams exceeded the output ceiling.
    pub truncated: bool,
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
            truncated: false,
        };
    }

    if let Some(target) = cd_target(trimmed, &base) {
        return match std::fs::canonicalize(&target) {
            Ok(next) if next.is_dir() => TerminalResult {
                output: String::new(),
                cwd: display(&next),
                code: 0,
                invalidate: false,
                truncated: false,
            },
            _ => TerminalResult {
                output: format!("cd: no such directory: {}", target.display()),
                cwd: display(&base),
                code: 1,
                invalidate: false,
                truncated: false,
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
            truncated: false,
        },
    }
}

/// Builds and bounds one shell invocation, returning combined output.
fn spawn(command: &str, cwd: &Path) -> Result<TerminalResult, String> {
    let mut child = shell(command)
        .current_dir(cwd)
        .env("FNSCOPE_NO_OPEN", "1")
        .env("FNSCOPE_TERMINAL", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start the shell: {error}"))?;

    let (sender, receiver) = mpsc::channel::<(bool, String, bool)>();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Some(mut stream) = stdout {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let (text, truncated) = read_bounded(&mut stream, MAX_OUTPUT_BYTES);
            let _ = sender.send((false, text, truncated));
        });
    }
    if let Some(mut stream) = stderr {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let (text, truncated) = read_bounded(&mut stream, MAX_OUTPUT_BYTES);
            let _ = sender.send((true, text, truncated));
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
    let mut truncated = false;
    for _ in 0..2 {
        match receiver.recv_timeout(Duration::from_secs(2)) {
            Ok((true, text, cut)) => {
                stderr_text.push_str(&text);
                truncated |= cut;
            }
            Ok((false, text, cut)) => {
                stdout_text.push_str(&text);
                truncated |= cut;
            }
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
            truncated,
        });
    }

    Ok(TerminalResult {
        output,
        cwd: display(cwd),
        code: status.and_then(|status| status.code()).unwrap_or(-1),
        invalidate: false,
        truncated,
    })
}

/// Reads at most `limit` bytes while still draining the pipe so the child never blocks.
fn read_bounded(stream: &mut impl Read, limit: usize) -> (String, bool) {
    let mut buffer = Vec::with_capacity(8192);
    let mut chunk = [0_u8; 8192];
    let mut truncated = false;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if buffer.len() < limit {
                    let take = (limit - buffer.len()).min(read);
                    buffer.extend_from_slice(&chunk[..take]);
                    if take < read {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&buffer).into_owned(), truncated)
}

/// Platform shell used for one command; the output is captured, not streamed.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;

    // CREATE_NO_WINDOW keeps PowerShell from flashing a console for each command.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut shell = Command::new("powershell");
    shell
        .args([
            "-NoLogo",
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            command,
        ])
        .creation_flags(CREATE_NO_WINDOW);
    shell
}

/// Platform shell used for one command; the output is captured, not streamed.
#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let executable = std::env::var_os("SHELL")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "sh".into());
    let mut shell = Command::new(executable);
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

/// Lossy display used by the terminal prompt; strips Windows' extended prefix.
fn display(path: &Path) -> String {
    strip_extended_prefix(&path.to_string_lossy())
}

/// Converts an extended Windows path prefix into the readable form.
fn strip_extended_prefix(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.to_owned()
    }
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

    #[test]
    fn bounded_reader_keeps_a_prefix_and_flags_truncation() {
        let data = vec![b'a'; 2048];
        let (text, truncated) = read_bounded(&mut &data[..], 100);
        assert_eq!(text.len(), 100);
        assert!(text.chars().all(|character| character == 'a'));
        assert!(truncated);

        let (whole, cut) = read_bounded(&mut &data[..], 4096);
        assert_eq!(whole.len(), 2048);
        assert!(!cut);
    }

    #[test]
    fn extended_windows_prefix_is_stripped_for_display() {
        assert_eq!(strip_extended_prefix(r"\\?\C:\Users\me"), r"C:\Users\me"); // culture-allow: absolute path: test input for the extended Windows prefix
        assert_eq!(
            strip_extended_prefix(r"\\?\UNC\server\share"),
            r"\\server\share"
        );
        assert_eq!(strip_extended_prefix("./src"), "./src");
    }
}
