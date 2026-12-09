//! One-command terminal runner for the desktop shell.
//!
//! A full PTY would buy prompts and streaming, but the locked scope allows a
//! command runner. Each Enter executes one bounded shell command in the active
//! workspace directory and returns the captured output; only `cd` is interpreted
//! so the session directory can change without keeping a shell alive.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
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

/// One streaming command's shared state, polled by the UI.
#[derive(Debug, Default)]
pub struct RunState {
    /// Text not yet collected by a poll.
    pending: String,
    /// Bytes already accepted into `pending`.
    captured: usize,
    /// True when at least one byte was dropped at the cap.
    truncated: bool,
    /// True after the process exited, timed out or was cancelled.
    done: bool,
    /// Process exit code, or -1.
    code: i32,
    /// Session directory shown by the prompt.
    cwd: String,
    /// True when a successful fnscope scan/open should refresh the workspace.
    invalidate: bool,
    /// True when the user pressed Stop.
    cancelled: bool,
    /// True when the 120 s timeout killed the process.
    timed_out: bool,
    /// Internal flag set by `cancel`.
    cancel: bool,
}

/// Shared handle for one running command.
pub type RunCell = Arc<Mutex<RunState>>;

/// Result of starting a command; `immediate` means it never needed a process.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartResult {
    /// Session directory after the start.
    pub cwd: String,
    /// A finished result for `cd`, an empty line or a spawn error.
    pub immediate: Option<PollResult>,
}

/// One chunk of streamed output plus the final metadata.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollResult {
    /// New output since the previous poll.
    pub text: String,
    /// True once the command has ended.
    pub done: bool,
    /// Session directory shown by the prompt.
    pub cwd: String,
    /// Process exit code, or -1.
    pub code: i32,
    /// True when a successful fnscope scan/open changed the store.
    pub invalidate: bool,
    /// True when output was dropped at the cap.
    pub truncated: bool,
    /// True when the user pressed Stop.
    pub cancelled: bool,
    /// True when the timeout killed the process.
    pub timed_out: bool,
}

/// Allocates an empty run cell.
pub fn new_run() -> RunCell {
    Arc::new(Mutex::new(RunState::default()))
}

/// Starts one command and streams its output into `run`.
pub fn start(command: &str, cwd: Option<&str>, run: RunCell) -> StartResult {
    let base = cwd
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let cwd_text = display(&base);
    {
        let mut state = run.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.cwd = cwd_text.clone();
    }
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return StartResult {
            cwd: cwd_text.clone(),
            immediate: Some(finished(cwd_text, 0, String::new())),
        };
    }
    if let Some(target) = cd_target(trimmed, &base) {
        return match std::fs::canonicalize(&target) {
            Ok(next) if next.is_dir() => {
                let next_text = display(&next);
                if let Ok(mut state) = run.lock() {
                    state.cwd = next_text.clone();
                }
                StartResult {
                    cwd: next_text.clone(),
                    immediate: Some(finished(next_text, 0, String::new())),
                }
            }
            _ => StartResult {
                cwd: cwd_text.clone(),
                immediate: Some(finished(
                    cwd_text,
                    1,
                    format!("cd: no such directory: {}", target.display()),
                )),
            },
        };
    }

    let invalidate = is_workspace_command(trimmed);
    let mut child = match shell(trimmed)
        .current_dir(&base)
        .env("FNSCOPE_NO_OPEN", "1")
        .env("FNSCOPE_TERMINAL", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return StartResult {
                cwd: cwd_text.clone(),
                immediate: Some(finished(
                    cwd_text,
                    -1,
                    format!("could not start the shell: {error}"),
                )),
            }
        }
    };
    let (sender, receiver) = mpsc::channel::<(bool, Vec<u8>)>();
    if let Some(stream) = child.stdout.take() {
        let sender = sender.clone();
        std::thread::spawn(move || pump(stream, false, sender));
    }
    if let Some(stream) = child.stderr.take() {
        let sender = sender.clone();
        std::thread::spawn(move || pump(stream, true, sender));
    }
    drop(sender);
    let state = Arc::clone(&run);
    let monitor_cwd = cwd_text.clone();
    std::thread::spawn(move || monitor(child, receiver, state, monitor_cwd, invalidate));
    StartResult {
        cwd: cwd_text,
        immediate: None,
    }
}

/// Returns the new text and the current completion state.
pub fn poll(run: &RunCell) -> PollResult {
    let mut state = run.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    PollResult {
        text: std::mem::take(&mut state.pending),
        done: state.done,
        cwd: state.cwd.clone(),
        code: state.code,
        invalidate: state.invalidate,
        truncated: state.truncated,
        cancelled: state.cancelled,
        timed_out: state.timed_out,
    }
}

/// Asks the monitor to kill the process.
pub fn cancel(run: &RunCell) {
    if let Ok(mut state) = run.lock() {
        state.cancel = true;
    }
}

/// Builds an immediate finished result.
fn finished(cwd: String, code: i32, text: String) -> PollResult {
    PollResult {
        text,
        done: true,
        cwd,
        code,
        invalidate: false,
        truncated: false,
        cancelled: false,
        timed_out: false,
    }
}

/// Reads one piped stream in small chunks and hands them to the monitor.
fn pump(mut stream: impl Read + Send + 'static, stderr: bool, sender: Sender<(bool, Vec<u8>)>) {
    let mut chunk = [0_u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if sender.send((stderr, chunk[..read].to_vec())).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

/// Drains currently available chunks into the shared state.
fn drain(receiver: &Receiver<(bool, Vec<u8>)>, run: &RunCell) {
    while let Ok((_stderr, bytes)) = receiver.try_recv() {
        push_text(run, &String::from_utf8_lossy(&bytes));
    }
}

/// Waits briefly for the readers to finish after exit.
fn drain_after_exit(receiver: &Receiver<(bool, Vec<u8>)>, run: &RunCell) {
    loop {
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok((_stderr, bytes)) => push_text(run, &String::from_utf8_lossy(&bytes)),
            Err(_) => break,
        }
    }
}

/// Appends text under the output cap, flagging truncation once.
fn push_text(run: &RunCell, text: &str) {
    let mut state = run.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut room = MAX_OUTPUT_BYTES.saturating_sub(state.captured);
    for character in text.chars() {
        let size = character.len_utf8();
        if size > room {
            state.truncated = true;
            break;
        }
        state.pending.push(character);
        state.captured += size;
        room -= size;
    }
}

/// Marks a run finished with its final metadata.
fn finish(
    run: &RunCell,
    cwd: String,
    code: i32,
    invalidate: bool,
    cancelled: bool,
    timed_out: bool,
    note: Option<String>,
) {
    let mut state = run.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(note) = note {
        state.pending.push_str(&note);
    }
    state.done = true;
    state.code = code;
    state.cwd = cwd;
    state.invalidate = invalidate;
    state.cancelled = cancelled;
    state.timed_out = timed_out;
}

/// Watches one child, drains its output and enforces timeout/cancel.
fn monitor(
    mut child: Child,
    receiver: Receiver<(bool, Vec<u8>)>,
    run: RunCell,
    cwd: String,
    invalidate: bool,
) {
    let started = Instant::now();
    loop {
        drain(&receiver, &run);
        if run.lock().map(|state| state.cancel).unwrap_or(false) {
            let _ = child.kill();
            let _ = child.wait();
            drain_after_exit(&receiver, &run);
            finish(
                &run,
                cwd,
                -1,
                false,
                true,
                false,
                Some("\n[cancelled]\n".to_owned()),
            );
            return;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                drain_after_exit(&receiver, &run);
                let code = status.code().unwrap_or(-1);
                finish(&run, cwd, code, invalidate && code == 0, false, false, None);
                return;
            }
            Ok(None) => {}
            Err(error) => {
                drain_after_exit(&receiver, &run);
                finish(
                    &run,
                    cwd,
                    -1,
                    false,
                    false,
                    false,
                    Some(format!("\n[could not wait for the command: {error}]\n")),
                );
                return;
            }
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            drain_after_exit(&receiver, &run);
            finish(
                &run,
                cwd,
                -1,
                false,
                false,
                true,
                Some(format!(
                    "\n[command timed out after {}s]\n",
                    TIMEOUT.as_secs()
                )),
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// One path completion returned to the prompt.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    /// Replacement for the last token, preserving the typed directory prefix.
    pub value: String,
    /// Whether the entry is a directory (useful for `cd`).
    pub is_dir: bool,
}

/// Lists directory entries matching the last path token for prompt completion.
pub fn complete(prefix: &str, cwd: Option<&str>) -> Vec<Completion> {
    let base = cwd
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let (dir_part, leaf) = split_completion_prefix(prefix);
    let search = completion_dir(&dir_part, &base);
    let Ok(entries) = std::fs::read_dir(&search) else {
        return Vec::new();
    };
    let leaf = leaf.to_lowercase();
    let mut completions = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !leaf.is_empty() && !name.to_lowercase().starts_with(&leaf) {
            continue;
        }
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        completions.push(Completion {
            value: format!("{dir_part}{name}"),
            is_dir,
        });
    }
    completions.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.value.to_lowercase().cmp(&right.value.to_lowercase()))
    });
    completions.truncate(30);
    completions
}

/// Separates the typed directory prefix from the leaf being completed.
fn split_completion_prefix(prefix: &str) -> (String, String) {
    let mut raw = prefix.trim();
    if let Some(rest) = raw.strip_prefix('"').or_else(|| raw.strip_prefix('\'')) {
        raw = rest;
    }
    if let Some(rest) = raw.strip_suffix('"').or_else(|| raw.strip_suffix('\'')) {
        raw = rest;
    }
    let separator = raw
        .char_indices()
        .filter(|(_, character)| *character == '/' || *character == '\\')
        .map(|(index, _)| index)
        .last();
    match separator {
        Some(index) => (raw[..=index].to_owned(), raw[index + 1..].to_owned()),
        None => (String::new(), raw.to_owned()),
    }
}

/// Resolves the directory to list, including `~` and relative prefixes.
fn completion_dir(dir_part: &str, base: &Path) -> PathBuf {
    if dir_part.is_empty() {
        return base.to_path_buf();
    }
    for prefix in ["~/", "~\\"] {
        if let Some(rest) = dir_part.strip_prefix(prefix) {
            if let Some(home) = home_dir() {
                return home.join(rest);
            }
        }
    }
    let path = PathBuf::from(dir_part);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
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

    #[test]
    fn completes_directories_from_a_prefix() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let base =
            std::env::temp_dir().join(format!("fnscope-complete-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(base.join("Videos")).expect("Videos");
        std::fs::create_dir_all(base.join("Documents")).expect("Documents");
        std::fs::write(base.join("report.txt"), "x").expect("file");

        let videos = complete("Vid", Some(base.to_str().expect("utf8 temp path")));
        assert_eq!(videos.len(), 1);
        assert_eq!(videos[0].value, "Videos");
        assert!(videos[0].is_dir);

        let docs = complete("Do", Some(base.to_str().expect("utf8 temp path")));
        assert!(docs.iter().any(|entry| entry.value == "Documents"));

        let all = complete("", Some(base.to_str().expect("utf8 temp path")));
        assert!(all
            .iter()
            .any(|entry| entry.value == "report.txt" && !entry.is_dir));
        assert!(all
            .iter()
            .any(|entry| entry.value == "Videos" && entry.is_dir));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn start_resolves_cd_without_a_process() {
        let run = new_run();
        let result = start("cd .", None, Arc::clone(&run));
        let immediate = result.immediate.expect("cd is immediate");
        assert!(immediate.done);
        assert_eq!(immediate.code, 0);
        let state = run.lock().expect("run state");
        assert!(!state.cwd.is_empty());
    }

    #[test]
    fn a_command_streams_its_output_before_exit() {
        let command = if cfg!(windows) {
            "echo streamed & ping -n 3 127.0.0.1 > NUL"
        } else {
            "printf streamed; sleep 1"
        };
        let run = new_run();
        let result = start(command, None, Arc::clone(&run));
        assert!(result.immediate.is_none(), "the command must spawn");
        let mut text = String::new();
        let mut saw_live = false;
        let mut done = false;
        for _ in 0..200 {
            let polled = poll(&run);
            text.push_str(&polled.text);
            if !polled.text.is_empty() && !polled.done {
                saw_live = true;
            }
            if polled.done {
                assert_eq!(polled.code, 0);
                done = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(done, "the command did not finish; output so far: {text:?}");
        assert!(text.contains("streamed"), "output: {text:?}");
        assert!(saw_live, "output only appeared after exit");
    }

    #[test]
    fn output_cap_flags_truncation_without_panicking() {
        let run = new_run();
        push_text(&run, &"a".repeat(MAX_OUTPUT_BYTES + 32));
        let polled = poll(&run);
        assert!(polled.truncated);
        assert_eq!(polled.text.len(), MAX_OUTPUT_BYTES);
    }

    #[test]
    fn cancel_ends_the_run() {
        let command = if cfg!(windows) {
            "ping -n 6 127.0.0.1 > NUL"
        } else {
            "sleep 5"
        };
        let run = new_run();
        let result = start(command, None, Arc::clone(&run));
        assert!(result.immediate.is_none());
        std::thread::sleep(Duration::from_millis(150));
        cancel(&run);
        let mut done = false;
        for _ in 0..200 {
            let polled = poll(&run);
            if polled.done {
                assert!(polled.cancelled);
                done = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(done, "cancel did not finish the run");
    }
}
