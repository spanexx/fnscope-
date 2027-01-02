//! Detached PTY session registry shared by the browser and desktop shells.

pub mod ansi;
pub mod lifecycle;
pub mod session;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use lifecycle::{prune_expired_locked, LifecyclePolicy};
use session::{CreateRequest, Session, SessionView};
#[cfg(test)]
use session::{Owner, SessionStatus};

/// Most concurrent sessions one server allows.
pub const MAX_SESSIONS: usize = 32;

/// Registry keyed by stable session id.
pub struct SessionRegistry {
    sessions: Arc<Mutex<HashMap<String, Arc<Session>>>>,
    next: AtomicU64,
    policy: LifecyclePolicy,
    max_sessions: usize,
}

impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SessionRegistry {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

impl SessionRegistry {
    /// Empty registry with the default lifecycle policy and cap.
    pub fn new() -> Self {
        Self::with_policy(LifecyclePolicy::default())
    }

    /// Empty registry with an explicit cleanup timing policy.
    pub fn with_policy(policy: LifecyclePolicy) -> Self {
        Self::build(policy, MAX_SESSIONS)
    }

    fn build(policy: LifecyclePolicy, max_sessions: usize) -> Self {
        let sessions = Arc::new(Mutex::new(HashMap::new()));
        spawn_reaper(Arc::downgrade(&sessions), policy);
        Self {
            sessions,
            next: AtomicU64::new(1),
            policy,
            max_sessions,
        }
    }

    #[cfg(test)]
    fn with_max_sessions(mut self, max_sessions: usize) -> Self {
        self.max_sessions = max_sessions;
        self
    }

    /// Validates cwd before evicting anything, matching `Session::spawn`.
    fn validate_cwd(request: &CreateRequest) -> Result<(), String> {
        if let Some(value) = request.cwd.as_deref() {
            if !Path::new(value).is_dir() {
                return Err(format!("cwd is not a directory: {value}"));
            }
        }
        Ok(())
    }

    /// Spawns a user shell or an agent command session, evicting the oldest exited
    /// session when the cap is reached.
    pub fn create(&self, request: CreateRequest) -> Result<SessionView, String> {
        Self::validate_cwd(&request)?;
        let mut evicted = Vec::new();
        let result = {
            let mut sessions = self.lock();
            prune_expired_locked(&mut sessions, Instant::now(), &self.policy, &mut evicted);
            if sessions.len() >= self.max_sessions {
                if let Some(id) = oldest_exited_id(&sessions) {
                    if let Some(session) = sessions.remove(&id) {
                        evicted.push(session);
                    }
                }
            }
            if sessions.len() >= self.max_sessions {
                Err(format!(
                    "too many terminal sessions (limit {}); close one first",
                    self.max_sessions
                ))
            } else {
                let sequence = self.next.fetch_add(1, Ordering::Relaxed);
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let id = format!("term-{sequence}-{nanos:x}");
                Session::spawn(id.clone(), &request).map(|session| {
                    let view = session.view();
                    sessions.insert(id, session);
                    view
                })
            }
        };
        kill_all(evicted);
        result
    }

    /// Active sessions, oldest first, after reaping expired rows.
    pub fn list(&self) -> Vec<SessionView> {
        let mut expired = Vec::new();
        let mut views: Vec<(Instant, SessionView)> = {
            let mut sessions = self.lock();
            prune_expired_locked(&mut sessions, Instant::now(), &self.policy, &mut expired);
            sessions
                .values()
                .map(|session| (session.started(), session.view()))
                .collect()
        };
        kill_all(expired);
        views.sort_by_key(|(started, _)| *started);
        views.into_iter().map(|(_, view)| view).collect()
    }

    /// One session by id after reaping expired rows.
    pub fn get(&self, id: &str) -> Option<Arc<Session>> {
        let mut expired = Vec::new();
        let session = {
            let mut sessions = self.lock();
            prune_expired_locked(&mut sessions, Instant::now(), &self.policy, &mut expired);
            sessions.get(id).cloned()
        };
        kill_all(expired);
        session
    }

    /// Kills and removes one session.
    pub fn remove(&self, id: &str) -> bool {
        let session = {
            let mut sessions = self.lock();
            sessions.remove(id)
        };
        if let Some(session) = session {
            session.kill();
            true
        } else {
            false
        }
    }

    /// Kills and removes sessions bound to one project scope or rooted under it.
    pub fn remove_for_project(&self, scope_id: &str, root: &Path) -> usize {
        let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let removed: Vec<Arc<Session>> = {
            let mut sessions = self.lock();
            let ids: Vec<String> = sessions
                .iter()
                .filter(|(_, session)| {
                    session.scope_id.as_deref() == Some(scope_id)
                        || session.cwd().is_some_and(|cwd| {
                            cwd == canonical.as_path() || cwd.starts_with(&canonical)
                        })
                })
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| sessions.remove(&id))
                .collect()
        };
        let count = removed.len();
        kill_all(removed);
        count
    }

    /// Kills and removes every terminal session owning one explicit scope id.
    pub fn remove_for_scope(&self, scope_id: &str) -> usize {
        let removed: Vec<Arc<Session>> = {
            let mut sessions = self.lock();
            let ids: Vec<String> = sessions
                .iter()
                .filter(|(_, session)| session.scope_id.as_deref() == Some(scope_id))
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| sessions.remove(&id))
                .collect()
        };
        let count = removed.len();
        kill_all(removed);
        count
    }

    /// Kills every owned session and clears the registry on shutdown.
    pub fn shutdown_all(&self) -> usize {
        let removed: Vec<Arc<Session>> = {
            let mut sessions = self.lock();
            sessions.drain().map(|(_, session)| session).collect()
        };
        let count = removed.len();
        kill_all(removed);
        count
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Longest-lived exited session by creation order, the first eviction candidate.
fn oldest_exited_id(sessions: &HashMap<String, Arc<Session>>) -> Option<String> {
    sessions
        .iter()
        .filter(|(_, session)| session.is_done())
        .min_by_key(|(_, session)| session.started())
        .map(|(id, _)| id.clone())
}

/// Kills removed sessions outside the registry lock.
fn kill_all(sessions: Vec<Arc<Session>>) {
    for session in sessions {
        session.kill();
    }
}

/// Background sweeper that reaps expired exited sessions without a request.
fn spawn_reaper(sessions: Weak<Mutex<HashMap<String, Arc<Session>>>>, policy: LifecyclePolicy) {
    let _ = std::thread::Builder::new()
        .name("fnscope-terminal-reaper".to_owned())
        .spawn(move || loop {
            std::thread::sleep(policy.sweep_interval);
            let Some(sessions) = sessions.upgrade() else {
                break;
            };
            let mut removed = Vec::new();
            {
                let mut map = sessions
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                prune_expired_locked(&mut map, Instant::now(), &policy, &mut removed);
            }
            kill_all(removed);
        });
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
#[path = "registry_tests.rs"]
mod tests;
