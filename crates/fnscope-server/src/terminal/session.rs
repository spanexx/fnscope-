//! One PTY-backed terminal session with a writer, reader thread and digest.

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

use super::ansi::AnsiBuffer;

/// Who owns the session; agent sessions are background by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    /// A shell the user opened.
    User,
    /// A session the assistant started.
    Agent,
}

impl Owner {
    /// Parses the wire value, defaulting to user.
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("agent") {
            Self::Agent
        } else {
            Self::User
        }
    }
}

/// Lifecycle shown on a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    /// The shell is waiting with no known command.
    Idle,
    /// A command or typed input is running.
    Running,
    /// Output stopped and the process is likely waiting for input.
    #[serde(rename = "awaiting_input")]
    AwaitingInput,
    /// The process ended.
    Exited,
}

/// One event from a session's reader/watcher.
#[derive(Clone, Debug)]
pub enum SessionEvent {
    /// Raw bytes exactly as the PTY produced them.
    Output(Vec<u8>),
    /// A lifecycle change.
    Status {
        /// New status.
        status: SessionStatus,
        /// Exit code when the process ended.
        exit_code: Option<i32>,
    },
}

/// Body of `POST /api/terminal/sessions`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRequest {
    /// `user` or `agent`.
    #[serde(default)]
    pub owner: String,
    /// Optional tab label.
    #[serde(default)]
    pub title: Option<String>,
    /// One command run through the shell; absent opens an interactive shell.
    #[serde(default)]
    pub command: Option<String>,
    /// Working directory for the session.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Terminal rows, clamped to a sane range.
    #[serde(default)]
    pub rows: Option<u16>,
    /// Terminal columns, clamped to a sane range.
    #[serde(default)]
    pub cols: Option<u16>,
}

/// Browser-facing session metadata.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    /// Stable session id.
    pub id: String,
    /// Tab label.
    pub title: String,
    /// User or agent.
    pub owner: Owner,
    /// Lifecycle state.
    pub status: SessionStatus,
    /// Exit code once ended.
    pub exit_code: Option<i32>,
    /// Command text for a command session; absent for an interactive shell.
    pub command: Option<String>,
}

/// One live PTY session.
pub struct Session {
    /// Stable id.
    pub id: String,
    /// Tab label.
    pub title: String,
    /// User or agent.
    pub owner: Owner,
    /// Command text for digest building; absent for an interactive shell.
    pub command: Option<String>,
    started: Instant,
    status: Mutex<SessionStatus>,
    exit_code: Mutex<Option<i32>>,
    duration_ms: Mutex<Option<u64>>,
    buffer: Mutex<AnsiBuffer>,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    events: tokio::sync::broadcast::Sender<SessionEvent>,
    done: tokio::sync::watch::Sender<bool>,
    /// Set by the reader thread once the PTY reaches EOF, so the watcher can
    /// publish the exit only after the final bytes are in the buffer.
    reader_eof: AtomicBool,
}

/// How long the watcher waits for the reader to drain after the child exits.
const READER_EOF_GRACE: Duration = Duration::from_secs(1);

/// Cursor-position report ConPTY waits for when it inherits the cursor.
#[cfg(windows)]
const CURSOR_POSITION_REPORT: &[u8] = b"\x1b[1;1R";

impl Session {
    /// Spawns one shell or command in a native PTY and starts its readers.
    pub fn spawn(id: String, request: &CreateRequest) -> Result<Arc<Self>, String> {
        let rows = request.rows.unwrap_or(24).clamp(2, 200);
        let cols = request.cols.unwrap_or(80).clamp(10, 400);
        let owner = Owner::parse(&request.owner);
        let command = request
            .command
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let is_command = command.is_some();
        // Reject a bad working directory before opening a PTY; silently falling
        // back to the server cwd would run the shell somewhere the caller never asked for.
        let cwd = match request.cwd.as_deref() {
            Some(value) => {
                let path = Path::new(value);
                if !path.is_dir() {
                    return Err(format!("cwd is not a directory: {value}"));
                }
                Some(path.to_path_buf())
            }
            None => None,
        };
        let (program, args) = shell_invocation(command.as_deref());
        let mut builder = CommandBuilder::new(&program);
        for arg in &args {
            builder.arg(arg);
        }
        if let Some(cwd) = cwd {
            builder.cwd(cwd);
        }
        builder.env("TERM", "xterm-256color");
        builder.env("COLORTERM", "truecolor");
        builder.env("FNSCOPE_TERMINAL", "1");
        if is_command {
            builder.env("FNSCOPE_NO_OPEN", "1");
        }

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| format!("could not open a PTY: {error}"))?;
        // portable-pty 0.9 asks ConPTY to inherit the cursor (`INHERIT_CURSOR`),
        // so the host requests a cursor-position report and holds the child's
        // console connection until one arrives. Answering before the spawn keeps
        // that handshake from parking the shell with no output and no input.
        #[cfg(windows)]
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|error| format!("could not write to the PTY: {error}"))?;
        #[cfg(windows)]
        writer
            .write_all(CURSOR_POSITION_REPORT)
            .and_then(|_| writer.flush())
            .map_err(|error| format!("could not answer the ConPTY cursor query: {error}"))?;
        let child = pair
            .slave
            .spawn_command(builder)
            .map_err(|error| format!("could not start {program}: {error}"))?;
        drop(pair.slave);
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| format!("could not read the PTY: {error}"))?;
        #[cfg(not(windows))]
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| format!("could not write to the PTY: {error}"))?;

        let title = request
            .title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| command.as_deref().map(clip_title))
            .unwrap_or_else(|| {
                Path::new(&program)
                    .file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "shell".to_owned())
            });
        let (events, _) = tokio::sync::broadcast::channel(512);
        let (done, _) = tokio::sync::watch::channel(false);
        let session = Arc::new(Self {
            id,
            title,
            owner,
            command,
            started: Instant::now(),
            status: Mutex::new(if is_command {
                SessionStatus::Running
            } else {
                SessionStatus::Idle
            }),
            exit_code: Mutex::new(None),
            duration_ms: Mutex::new(None),
            buffer: Mutex::new(AnsiBuffer::default()),
            writer: Mutex::new(writer),
            master: Mutex::new(pair.master),
            child: Mutex::new(Some(child)),
            events,
            done,
            reader_eof: AtomicBool::new(false),
        });
        start_reader(Arc::clone(&session), reader);
        start_watcher(Arc::clone(&session));
        Ok(session)
    }

    fn record(&self, bytes: &[u8]) {
        {
            let mut buffer = self
                .buffer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            buffer.push(bytes);
        }
        let _ = self.events.send(SessionEvent::Output(bytes.to_vec()));
    }

    fn set_status(&self, status: SessionStatus) {
        let mut current = self
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *current == status || *current == SessionStatus::Exited {
            return;
        }
        *current = status;
        let exit_code = *self
            .exit_code
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = self.events.send(SessionEvent::Status { status, exit_code });
    }

    fn mark_exited(&self, code: i32) {
        {
            let mut status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *status == SessionStatus::Exited {
                return;
            }
            *status = SessionStatus::Exited;
        }
        {
            let mut exit_code = self
                .exit_code
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *exit_code = Some(code);
        }
        {
            let mut duration = self
                .duration_ms
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *duration = Some(self.started.elapsed().as_millis() as u64);
        }
        let _ = self.events.send(SessionEvent::Status {
            status: SessionStatus::Exited,
            exit_code: Some(code),
        });
        // `send_replace` notifies a watcher that subscribes after an early exit.
        self.done.send_replace(true);
    }

    /// Current lifecycle state.
    pub fn status(&self) -> SessionStatus {
        *self
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// True once the process has ended.
    pub fn is_done(&self) -> bool {
        self.status() == SessionStatus::Exited
    }

    /// Exit code, once known.
    pub fn exit_code(&self) -> Option<i32> {
        *self
            .exit_code
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Elapsed milliseconds since the session started.
    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// How long the process ran; `None` until it exits.
    pub fn duration_ms(&self) -> Option<u64> {
        *self
            .duration_ms
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Creation instant, used to order tabs deterministically.
    pub fn started(&self) -> Instant {
        self.started
    }

    /// Browser-facing metadata.
    pub fn view(&self) -> SessionView {
        SessionView {
            id: self.id.clone(),
            title: self.title.clone(),
            owner: self.owner,
            status: self.status(),
            exit_code: self.exit_code(),
            command: self.command.clone(),
        }
    }

    /// Writes raw bytes (including `\x03` for Ctrl+C) to the PTY.
    pub fn write(&self, input: &str) -> Result<(), String> {
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        writer
            .write_all(input.as_bytes())
            .and_then(|_| writer.flush())
            .map_err(|error| format!("could not write to the terminal: {error}"))?;
        self.set_status(SessionStatus::Running);
        Ok(())
    }

    /// Resizes the PTY.
    pub fn resize(&self, rows: u16, cols: u16) -> Result<(), String> {
        let master = self
            .master
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        master
            .resize(PtySize {
                rows: rows.clamp(2, 200),
                cols: cols.clamp(10, 400),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| format!("could not resize the terminal: {error}"))
    }

    /// Kills the process group where the platform allows, then the child; the
    /// watcher records the exit.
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
            let _ = child.kill();
        }
        self.mark_exited(-1);
    }

    /// ANSI-stripped tail.
    pub fn tail(&self, lines: usize) -> String {
        self.buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .tail(lines)
    }

    /// Full cleaned retained output for `terminal.run` before it is spilled or bounded.
    pub fn output(&self) -> String {
        self.buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .output()
    }

    /// Digest with the command/exit/duration header.
    pub fn digest(&self, command: &str, code: i32, duration_ms: u64) -> String {
        self.buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .digest(command, code, duration_ms)
    }

    /// Subscribes to raw output and status events.
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }

    /// Waits for the process to end, up to `timeout`.
    pub async fn wait_done(&self, timeout: Duration) -> bool {
        let mut receiver = self.done.subscribe();
        if *receiver.borrow() {
            return true;
        }
        let wait = async {
            while !*receiver.borrow_and_update() {
                if receiver.changed().await.is_err() {
                    break;
                }
            }
        };
        tokio::time::timeout(timeout, wait).await.is_ok()
    }
}

/// Reads PTY bytes until EOF and forwards them to the session.
fn start_reader(session: Arc<Session>, mut reader: Box<dyn Read + Send>) {
    let weak = Arc::downgrade(&session);
    drop(session);
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    let Some(session) = weak.upgrade() else {
                        break;
                    };
                    session.record(&buffer[..read]);
                }
                Err(_) => break,
            }
        }
        // The reader stopping is the only proof that no further bytes can arrive.
        if let Some(session) = weak.upgrade() {
            session.reader_eof.store(true, Ordering::SeqCst);
        }
    });
}

/// Polls the child and records its exit code.
fn start_watcher(session: Arc<Session>) {
    let weak = Arc::downgrade(&session);
    drop(session);
    std::thread::spawn(move || loop {
        let Some(session) = weak.upgrade() else {
            break;
        };
        if session.status() == SessionStatus::Exited {
            break;
        }
        let code = {
            let mut child = session
                .child
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match child.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => Some(status.exit_code() as i32),
                    Ok(None) => None,
                    Err(_) => Some(-1),
                },
                None => Some(-1),
            }
        };
        if let Some(code) = code {
            // Wait briefly for the reader to drain the last bytes so the exit
            // digest and SSE status cannot overtake the final output.
            let deadline = Instant::now() + READER_EOF_GRACE;
            while !session.reader_eof.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            session.mark_exited(code);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    });
}

/// Picks the shell and builds the command form for the platform.
fn shell_invocation(command: Option<&str>) -> (String, Vec<String>) {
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
enum ShellFamily {
    PowerShell,
    Cmd,
    Posix,
}

fn shell_family(program: &str) -> ShellFamily {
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

fn default_shell() -> String {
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

fn clip_title(command: &str) -> String {
    let first = command.lines().next().unwrap_or(command).trim();
    first.chars().take(48).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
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
