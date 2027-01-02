use std::{
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};

use super::super::ansi::AnsiBuffer;

use super::helpers::*;
use super::runtime::*;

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
    /// Active scope whose canonical root is the default working directory.
    #[serde(default)]
    pub scope_id: Option<String>,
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
    /// Scope that requested this session, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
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
    /// Scope whose workspace root seeded this session, when known.
    pub scope_id: Option<String>,
    /// Canonical working directory bound to this session, when one was supplied.
    pub(super) cwd: Option<PathBuf>,
    pub(super) started: Instant,
    pub(super) status: Mutex<SessionStatus>,
    pub(super) exit_code: Mutex<Option<i32>>,
    pub(super) duration_ms: Mutex<Option<u64>>,
    /// Instant the process ended, used by TTL/LRU cleanup.
    pub(super) exited_at: Mutex<Option<Instant>>,
    /// Per-session post-exit grace overriding the owner TTL.
    pub(super) retire_grace: Mutex<Option<Duration>>,
    pub(super) buffer: Mutex<AnsiBuffer>,
    pub(super) writer: Mutex<Box<dyn Write + Send>>,
    pub(super) master: Mutex<Box<dyn MasterPty + Send>>,
    pub(super) child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    pub(super) events: tokio::sync::broadcast::Sender<SessionEvent>,
    pub(super) done: tokio::sync::watch::Sender<bool>,
    /// Set by the reader thread once the PTY reaches EOF, so the watcher can
    /// publish the exit only after the final bytes are in the buffer.
    pub(super) reader_eof: AtomicBool,
}

/// How long the watcher waits for the reader to drain after the child exits.
pub(super) const READER_EOF_GRACE: Duration = Duration::from_secs(1);

/// Cursor-position report ConPTY waits for when it inherits the cursor.
#[cfg(windows)]
pub(super) const CURSOR_POSITION_REPORT: &[u8] = b"\x1b[1;1R";
