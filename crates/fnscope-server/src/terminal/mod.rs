//! Detached PTY session registry shared by the browser and desktop shells.

pub mod ansi;
pub mod session;

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use session::{CreateRequest, Session, SessionView};
#[cfg(test)]
use session::{Owner, SessionStatus};

/// Most concurrent sessions one server allows.
pub const MAX_SESSIONS: usize = 32;

/// Registry keyed by stable session id.
pub struct SessionRegistry {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    next: AtomicU64,
}

impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionRegistry {
    /// Empty registry; sessions are created on demand.
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Spawns a user shell or an agent command session.
    pub fn create(&self, request: CreateRequest) -> Result<SessionView, String> {
        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if sessions.len() >= MAX_SESSIONS {
            return Err(format!(
                "too many terminal sessions (limit {MAX_SESSIONS}); close one first"
            ));
        }
        let sequence = self.next.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = format!("term-{sequence}-{nanos:x}");
        let session = Session::spawn(id.clone(), &request)?;
        let view = session.view();
        sessions.insert(id, session);
        Ok(view)
    }

    /// Active sessions, oldest first.
    pub fn list(&self) -> Vec<SessionView> {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut views: Vec<(std::time::Instant, SessionView)> = sessions
            .values()
            .map(|session| (session.started(), session.view()))
            .collect();
        views.sort_by_key(|(started, _)| *started);
        views.into_iter().map(|(_, view)| view).collect()
    }

    /// One session by id.
    pub fn get(&self, id: &str) -> Option<Arc<Session>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .cloned()
    }

    /// Kills and removes one session.
    pub fn remove(&self, id: &str) -> bool {
        let session = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        if let Some(session) = session {
            session.kill();
            true
        } else {
            false
        }
    }
}

/// The lifecycle state of a session as text for tests and previews.
#[cfg(test)]
pub fn status_label(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Idle => "idle",
        SessionStatus::Running => "running",
        SessionStatus::AwaitingInput => "awaiting_input",
        SessionStatus::Exited => "exited",
    }
}

/// The owner of a session as text.
#[cfg(test)]
pub fn owner_label(owner: Owner) -> &'static str {
    match owner {
        Owner::User => "user",
        Owner::Agent => "agent",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn command_request(command: &str) -> CreateRequest {
        CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some(command.to_owned()),
            cwd: None,
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        }
    }

    fn user_request() -> CreateRequest {
        CreateRequest {
            owner: "user".to_owned(),
            title: None,
            command: None,
            cwd: None,
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        }
    }

    fn wait_until_done(session: &Arc<Session>) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if session.is_done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    #[test]
    fn a_command_session_exits_with_a_clean_digest() {
        let registry = SessionRegistry::new();
        let view = registry
            .create(command_request("printf terminal-ok"))
            .expect("create");
        assert_eq!(owner_label(view.owner), "agent");
        let session = registry.get(&view.id).expect("session");
        assert!(wait_until_done(&session), "command did not finish");
        let code = session.exit_code().expect("exit code");
        let digest = session.digest("printf terminal-ok", code, session.elapsed_ms());
        assert!(digest.contains("terminal-ok"), "digest: {digest}");
        assert!(!digest.contains('\u{1b}'), "digest contains an escape");
        assert!(digest.starts_with("printf terminal-ok \u{b7} exit 0"));
        assert!(registry.remove(&view.id));
        assert!(registry.get(&view.id).is_none());
    }

    #[test]
    fn a_user_shell_accepts_input_and_returns_a_tail() {
        let registry = SessionRegistry::new();
        let view = registry.create(user_request()).expect("create");
        let session = registry.get(&view.id).expect("session");
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            let tail = session.tail(25);
            if tail.contains('$') || tail.contains('#') || tail.contains('>') {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        // The typed text keeps `$((1+1))`; only an executed shell can print
        // `shell-2-ok`, so this asserts command output rather than echo.
        session.write("echo shell-$((1+1))-ok\r").expect("write");
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if session.tail(25).contains("shell-2-ok") {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let tail = session.tail(25);
        assert!(
            tail.contains("shell-2-ok"),
            "tail: {tail:?} status: {:?} exit: {:?}",
            session.status(),
            session.exit_code()
        );
        registry.remove(&view.id);
    }

    #[test]
    fn a_command_session_accepts_input() {
        // `cat` is a Unix stdin echo; PowerShell's `cat` alias is not. Read one
        // line explicitly on Windows so the assertion is about command input,
        // not about which executable named `cat` happens to be on PATH.
        let command = if cfg!(windows) {
            "$line = [Console]::In.ReadLine(); Write-Output $line"
        } else {
            "cat"
        };
        let registry = SessionRegistry::new();
        let view = registry.create(command_request(command)).expect("create");
        let session = registry.get(&view.id).expect("session");
        std::thread::sleep(Duration::from_millis(300));
        session.write("hello-input\r").expect("write");
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if session.tail(25).contains("hello-input") {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let tail = session.tail(25);
        assert!(tail.contains("hello-input"), "tail: {tail:?}");
        registry.remove(&view.id);
    }

    #[test]
    fn list_is_oldest_first_and_resize_is_accepted() {
        let registry = SessionRegistry::new();
        let first = registry.create(user_request()).expect("first");
        let second = registry.create(user_request()).expect("second");
        let sessions = registry.list();
        assert_eq!(
            sessions.first().map(|view| view.id.as_str()),
            Some(first.id.as_str())
        );
        assert!(sessions.iter().any(|view| view.id == second.id));
        let session = registry.get(&second.id).expect("second session");
        session.resize(40, 100).expect("resize");
        registry.remove(&first.id);
        registry.remove(&second.id);
    }

    #[test]
    fn status_and_owner_labels_are_stable() {
        assert_eq!(status_label(SessionStatus::AwaitingInput), "awaiting_input");
        assert_eq!(owner_label(Owner::Agent), "agent");
    }

    #[test]
    fn awaiting_input_keeps_its_explicit_wire_name() {
        assert_eq!(
            serde_json::to_string(&SessionStatus::AwaitingInput).expect("serialize"),
            "\"awaiting_input\""
        );
        assert_eq!(
            serde_json::to_string(&SessionStatus::Running).expect("serialize"),
            "\"running\""
        );
    }
}
