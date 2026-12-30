//! Persistent event-driven waits: timers, commands, file changes and internal events.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use fnscope_store::SessionWaitRecord;
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::AppState;

static WAIT_CREATED: OnceLock<broadcast::Sender<String>> = OnceLock::new();
static WAIT_EVENTS: OnceLock<broadcast::Sender<(String, Value)>> = OnceLock::new();

fn created_channel() -> &'static broadcast::Sender<String> {
    WAIT_CREATED.get_or_init(|| broadcast::channel(256).0)
}

fn event_channel() -> &'static broadcast::Sender<(String, Value)> {
    WAIT_EVENTS.get_or_init(|| broadcast::channel(256).0)
}

/// Signals the wake engine that a wait row was created or restored.
pub fn notify_wait_created(id: &str) {
    let _ = created_channel().send(id.to_owned());
}

/// Publishes one internal event that `wait.for { kind: "event" }` predicates observe.
pub fn publish_event(name: &str, payload: Value) {
    let _ = event_channel().send((name.trim().to_owned(), payload));
}

/// Starts the per-server wake listener; safe to call once per router build.
pub fn spawn_engine(state: std::sync::Arc<AppState>) {
    let mut created = created_channel().subscribe();
    let mut events = event_channel().subscribe();
    tokio::spawn(async move {
        // Re-arm persisted waits. Command waits are deliberately not re-run
        // after a restart; they are failed closed and the model re-registers.
        if let Some(store) = state.registry.store() {
            if let Ok(waits) = store.list_session_waits("waiting") {
                for wait in waits {
                    if wait.wait_kind == "command" {
                        let _ = store.finish_session_wait(
                            &wait.id,
                            "failed",
                            Some(&json!({
                                "reason": "server restarted; re-register this command wait"
                            })),
                        );
                    } else {
                        schedule_wait(std::sync::Arc::clone(&state), wait);
                    }
                }
            }
        }
        loop {
            tokio::select! {
                id = created.recv() => {
                    let Ok(id) = id else { break };
                    if let Some(store) = state.registry.store() {
                        if let Ok(Some(wait)) = store.get_session_wait(&id) {
                            if wait.status == "waiting" {
                                schedule_wait(std::sync::Arc::clone(&state), wait);
                            }
                        }
                    }
                }
                event = events.recv() => {
                    if event.is_err() { break; }
                }
            }
        }
    });
}

fn schedule_wait(state: std::sync::Arc<AppState>, wait: SessionWaitRecord) {
    let predicate: Value = serde_json::from_str(&wait.predicate_json).unwrap_or(Value::Null);
    tokio::spawn(async move {
        let fired = match wait.wait_kind.as_str() {
            "timer" => wait_timer(&predicate).await,
            "event" => wait_event(&predicate).await,
            "file" => wait_file(&wait, &predicate).await,
            "command" => wait_command(&wait, &predicate).await,
            other => Some(json!({ "error": format!("unknown wait kind: {other}") })),
        };
        let Some(payload) = fired else {
            return;
        };
        let Some(store) = state.registry.store() else {
            return;
        };
        let fired_ok = store
            .finish_session_wait(&wait.id, "fired", Some(&payload))
            .unwrap_or(false);
        if fired_ok {
            wake_session(&state, &wait, &payload).await;
        }
    });
}

async fn wait_timer(predicate: &Value) -> Option<Value> {
    let delay_ms = if let Some(ms) = predicate.get("milliseconds").and_then(Value::as_u64) {
        ms
    } else if let Some(seconds) = predicate.get("seconds").and_then(Value::as_u64) {
        seconds.saturating_mul(1000)
    } else if let Some(at) = predicate.get("at").and_then(Value::as_str) {
        let target = chrono::DateTime::parse_from_rfc3339(at).ok()?;
        let ms = target.timestamp_millis() - chrono::Utc::now().timestamp_millis();
        ms.max(0) as u64
    } else {
        return None;
    };
    tokio::time::sleep(Duration::from_millis(delay_ms.min(7 * 24 * 60 * 60 * 1000))).await;
    Some(json!({ "kind": "timer", "firedAt": chrono::Utc::now().to_rfc3339() }))
}

async fn wait_event(predicate: &Value) -> Option<Value> {
    let wanted = predicate
        .get("event")
        .and_then(Value::as_str)?
        .trim()
        .to_owned();
    if wanted.is_empty() {
        return None;
    }
    let mut rx = event_channel().subscribe();
    loop {
        match rx.recv().await {
            Ok((name, payload)) if name == wanted => {
                return Some(json!({ "kind": "event", "event": name, "payload": payload }));
            }
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
}

async fn wait_file(wait: &SessionWaitRecord, predicate: &Value) -> Option<Value> {
    use notify::{RecursiveMode, Watcher};

    let root = PathBuf::from(&wait.project_scope_id);
    let relative = predicate.get("path").and_then(Value::as_str)?.trim();
    if relative.is_empty() {
        return None;
    }
    let target = if PathBuf::from(relative).is_absolute() {
        PathBuf::from(relative)
    } else {
        root.join(relative)
    };
    let watch_dir = if target.is_dir() {
        target.clone()
    } else {
        target
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| root.clone())
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel::<notify::Result<notify::Event>>(16);
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = tx.blocking_send(event);
    })
    .ok()?;
    watcher
        .watch(&watch_dir, RecursiveMode::NonRecursive)
        .ok()?;
    let watched_name = target.file_name().map(|name| name.to_owned());
    loop {
        let event = rx.recv().await?.ok()?;
        if event.paths.is_empty() {
            continue;
        }
        let matches = event.paths.iter().any(|path| {
            path == &target
                || watched_name
                    .as_ref()
                    .is_some_and(|name| path.file_name() == Some(name.as_os_str()))
        });
        if matches {
            return Some(json!({
                "kind": "file",
                "path": target.to_string_lossy(),
                "event": format!("{:?}", event.kind),
            }));
        }
    }
}

async fn wait_command(_wait: &SessionWaitRecord, predicate: &Value) -> Option<Value> {
    let command = predicate.get("command").and_then(Value::as_str)?.trim();
    if command.is_empty() {
        return None;
    }
    let cwd = predicate.get("cwd").and_then(Value::as_str);
    let mut process = if cfg!(windows) {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    } else {
        let mut cmd = tokio::process::Command::new("sh");
        cmd.args(["-lc", command]);
        cmd
    };
    if let Some(cwd) = cwd {
        process.current_dir(cwd);
    }
    let output = process.output().await.ok()?;
    Some(json!({
        "kind": "command",
        "exitCode": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout).chars().take(2000).collect::<String>(),
        "stderr": String::from_utf8_lossy(&output.stderr).chars().take(2000).collect::<String>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn timer_wait_resolves_after_the_requested_delay() {
        let started = std::time::Instant::now();
        let fired = wait_timer(&json!({ "milliseconds": 10 }))
            .await
            .expect("timer payload");
        assert_eq!(fired["kind"], "timer");
        assert!(started.elapsed() >= Duration::from_millis(8));
        assert!(wait_timer(&json!({})).await.is_none());
    }

    #[tokio::test]
    async fn event_wait_resolves_only_for_its_named_event() {
        let predicate = json!({ "event": "deploy.done" });
        let task = tokio::spawn(async move { wait_event(&predicate).await });
        tokio::task::yield_now().await;
        publish_event("other.event", json!({ "ignored": true }));
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert!(!task.is_finished());
        publish_event("deploy.done", json!({ "ok": true }));
        let fired = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("event wait resolves")
            .expect("join")
            .expect("payload");
        assert_eq!(fired["event"], "deploy.done");
        assert_eq!(fired["payload"]["ok"], true);
    }
}

async fn wake_session(state: &std::sync::Arc<AppState>, wait: &SessionWaitRecord, payload: &Value) {
    let Some(scope) = crate::session::find_session_scope(state, &wait.project_scope_id) else {
        return;
    };
    let detail = payload.to_string();
    let prompt = format!(
        "A persistent wait you registered fired.\nWait id: {}\nKind: {}\nPayload: {detail}\n\
         Continue the task that was waiting. Inspect any changed state before mutating, and do \
         not repeat completed work.",
        wait.id, wait.wait_kind
    );
    let request = crate::assistant::AssistantRequest {
        question: prompt,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        agent_loop: true,
        origin: Some(format!("wait:{}", wait.id)),
        ..crate::assistant::AssistantRequest::default()
    };
    let state_for_task = std::sync::Arc::clone(state);
    tokio::spawn(async move {
        let _ = crate::answer_via_task(&state_for_task, &scope.id, request).await;
    });
}
