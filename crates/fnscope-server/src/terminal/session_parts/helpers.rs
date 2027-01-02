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
use super::runtime::*;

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
        let session_cwd = cwd
            .as_ref()
            .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()));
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
            scope_id: request.scope_id.clone(),
            cwd: session_cwd,
            started: Instant::now(),
            status: Mutex::new(if is_command {
                SessionStatus::Running
            } else {
                SessionStatus::Idle
            }),
            exit_code: Mutex::new(None),
            duration_ms: Mutex::new(None),
            exited_at: Mutex::new(None),
            retire_grace: Mutex::new(None),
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

    pub(super) fn record(&self, bytes: &[u8]) {
        {
            let mut buffer = self
                .buffer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            buffer.push(bytes);
        }
        let _ = self.events.send(SessionEvent::Output(bytes.to_vec()));
    }

    pub(super) fn set_status(&self, status: SessionStatus) {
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

    pub(super) fn mark_exited(&self, code: i32) {
        {
            let mut exited_at = self
                .exited_at
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if exited_at.is_none() {
                *exited_at = Some(Instant::now());
            }
        }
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

    /// Canonical working directory bound to this session, when one was supplied.
    pub fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// Instant the process ended, once known; drives TTL/LRU cleanup.
    pub fn exited_at(&self) -> Option<Instant> {
        *self
            .exited_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Sets the short post-exit grace used by one-off agent command sessions.
    pub fn set_retire_grace(&self, grace: Duration) {
        *self
            .retire_grace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(grace);
    }

    /// Per-session post-exit grace overriding the registry owner TTL.
    pub fn retire_grace(&self) -> Option<Duration> {
        *self
            .retire_grace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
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
            scope_id: self.scope_id.clone(),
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
pub(super) fn start_reader(session: Arc<Session>, mut reader: Box<dyn Read + Send>) {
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
pub(super) fn start_watcher(session: Arc<Session>) {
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
