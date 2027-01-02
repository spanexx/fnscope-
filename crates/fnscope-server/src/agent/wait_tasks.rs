//! Cancellation registry and bounded lifetimes for persistent wait tasks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use fnscope_store::SessionWaitRecord;
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::AppState;

const MAX_WAIT_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MIN_WAIT_TIMEOUT: Duration = Duration::from_millis(10);

struct WaitTaskEntry {
    generation: u64,
    cancel: watch::Sender<bool>,
    project_scope_id: String,
    assistant_session_id: String,
    owner_key: String,
}

fn registry() -> &'static Mutex<HashMap<String, WaitTaskEntry>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, WaitTaskEntry>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

async fn wait_cancelled(receiver: &mut watch::Receiver<bool>) {
    if *receiver.borrow() {
        return;
    }
    while receiver.changed().await.is_ok() {
        if *receiver.borrow() {
            return;
        }
    }
}

fn requested_timeout(predicate: &Value, fallback: Duration) -> Duration {
    let millis = predicate
        .get("timeoutMilliseconds")
        .and_then(Value::as_f64)
        .or_else(|| {
            predicate
                .get("timeoutSeconds")
                .and_then(Value::as_f64)
                .map(|seconds| seconds * 1000.0)
        });
    match millis {
        Some(value) if value.is_finite() && value > 0.0 => {
            Duration::from_millis((value as u64).clamp(
                MIN_WAIT_TIMEOUT.as_millis() as u64,
                MAX_WAIT_LIFETIME.as_millis() as u64,
            ))
        }
        Some(_) => MIN_WAIT_TIMEOUT,
        None => fallback,
    }
}

fn unregister(id: &str, generation: u64) {
    let mut map = registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if map
        .get(id)
        .is_some_and(|entry| entry.generation == generation)
    {
        map.remove(id);
    }
}

fn cancel_matching(matches: impl Fn(&WaitTaskEntry) -> bool) -> usize {
    let removed: Vec<WaitTaskEntry> = {
        let mut map = registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let keys: Vec<String> = map
            .iter()
            .filter(|(_, entry)| matches(entry))
            .map(|(key, _)| key.to_string())
            .collect();
        keys.into_iter()
            .filter_map(|key| map.remove(&key))
            .collect()
    };
    let count = removed.len();
    for entry in removed {
        let _ = entry.cancel.send(true);
    }
    count
}

/// Schedules one persisted wait row and registers its cancellation handle.
pub(super) fn schedule_wait(state: Arc<AppState>, wait: SessionWaitRecord) {
    let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
    let (cancel, mut cancel_rx) = watch::channel(false);
    {
        let mut map = registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(previous) = map.insert(
            wait.id.clone(),
            WaitTaskEntry {
                generation,
                cancel,
                project_scope_id: wait.project_scope_id.clone(),
                assistant_session_id: wait.assistant_session_id.clone(),
                owner_key: wait.owner_key.clone(),
            },
        ) {
            let _ = previous.cancel.send(true);
        }
    }
    let state_for_task = Arc::clone(&state);
    tokio::spawn(async move {
        let predicate: Value = serde_json::from_str(&wait.predicate_json).unwrap_or(Value::Null);
        let budget = if wait.wait_kind == "command" {
            MAX_WAIT_LIFETIME
        } else {
            requested_timeout(&predicate, MAX_WAIT_LIFETIME)
        };
        let outcome = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancel_rx) => None,
            timed = tokio::time::timeout(budget, super::run_wait(&wait, &predicate)) => {
                match timed {
                    Ok(Some(payload)) => Some(payload),
                    Ok(None) => Some(json!({
                        "kind": wait.wait_kind,
                        "error": "wait predicate could not be evaluated",
                    })),
                    Err(_) => Some(json!({
                        "kind": wait.wait_kind,
                        "timedOut": true,
                        "reason": "wait timed out",
                    })),
                }
            }
        };
        unregister(&wait.id, generation);
        let Some(payload) = outcome else {
            return;
        };
        let Some(store) = state_for_task.registry.store() else {
            return;
        };
        let timed_out = payload
            .get("timedOut")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let status = if timed_out { "expired" } else { "fired" };
        let finished = store
            .finish_session_wait(&wait.id, status, Some(&payload))
            .unwrap_or(false);
        if finished && !timed_out {
            super::wake_session(&state_for_task, &wait, &payload).await;
        }
    });
}

/// Cancels one wait task by row id; returns true when a live task was stopped.
pub fn cancel_wait_task(id: &str) -> bool {
    let entry = {
        let mut map = registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.remove(id)
    };
    if let Some(entry) = entry {
        let _ = entry.cancel.send(true);
        true
    } else {
        false
    }
}

/// Cancels every wait task registered for a project scope key.
pub fn cancel_wait_tasks_for_project(project_scope_id: &str) -> usize {
    let derived = fnscope_store::scope_id_for_root(project_scope_id);
    cancel_matching(|entry| {
        entry.project_scope_id == project_scope_id || entry.project_scope_id == derived
    })
}

/// Cancels every wait task registered for one assistant session id.
pub fn cancel_wait_tasks_for_session(assistant_session_id: &str) -> usize {
    cancel_matching(|entry| entry.assistant_session_id == assistant_session_id)
}

/// Cancels every wait task owned by one owner key inside a project scope.
pub fn cancel_wait_tasks_for_owner(project_scope_id: &str, owner_key: &str) -> usize {
    let derived = fnscope_store::scope_id_for_root(project_scope_id);
    cancel_matching(|entry| {
        (entry.project_scope_id == project_scope_id || entry.project_scope_id == derived)
            && entry.owner_key == owner_key
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-wait-task-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[tokio::test]
    async fn cancelling_a_wait_task_stops_it_before_the_event_fires() {
        let dir = temp_dir("cancel");
        let state = Arc::new(AppState::new(crate::WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: "default".to_owned(),
            bind: "127.0.0.1:0".parse().expect("bind"),
            invoke_mode: crate::InvokeMode::Simulate,
            watch: false,
            db_path: Some(dir.join("fnscope.db")),
        }));
        let store = state.registry.store().expect("store");
        let session = store
            .get_or_create_assistant_session("/wait/project")
            .expect("session");
        let wait = store
            .create_session_wait(
                "/wait/project",
                &session.id,
                "trn_wait",
                "event",
                &json!({ "event": "never.arrives" }),
                None,
            )
            .expect("wait");
        schedule_wait(Arc::clone(&state), wait.clone());
        tokio::task::yield_now().await;
        assert!(cancel_wait_task(&wait.id));
        super::super::publish_event("never.arrives", json!({ "ok": true }));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let stored = store
            .get_session_wait(&wait.id)
            .expect("read wait")
            .expect("row");
        assert_eq!(
            stored.status, "waiting",
            "a cancelled task must not finish its wait row"
        );
        assert!(!cancel_wait_task(&wait.id));
        let _ = std::fs::remove_dir_all(dir);
    }
}
