#![allow(unused_imports, dead_code)]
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

#[path = "session_parts/core.rs"]
mod core;
#[path = "session_parts/helpers.rs"]
mod helpers;
#[path = "session_parts/process_tree.rs"]
mod process_tree;
#[path = "session_parts/runtime.rs"]
mod runtime;
pub use core::CreateRequest;
pub use core::Owner;
pub use core::Session;
pub use core::SessionEvent;
pub use core::SessionStatus;
pub use core::SessionView;
#[cfg(windows)]
use core::CURSOR_POSITION_REPORT;
use core::READER_EOF_GRACE;
use helpers::start_reader;
use helpers::start_watcher;
use runtime::clip_title;
use runtime::default_shell;
use runtime::shell_family;
use runtime::shell_invocation;
use runtime::ShellFamily;
