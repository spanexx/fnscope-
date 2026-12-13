//! Server-owned UI command bridge.
//!
//! A tool arms one command, the browser executes it and posts an acknowledgement
//! with its refreshed screen snapshot, and the tool returns that snapshot as its
//! observation. A timeout is a clean observation, never a hung turn.

use crate::agent::stream;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a tool waits for the browser acknowledgement.
const ACK_TIMEOUT: Duration = Duration::from_secs(6);

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<Value>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<Value>>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolves one command; false when it is unknown or expired.
pub fn reply(command_id: &str, snapshot: Value) -> bool {
    let sender = pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(command_id);
    match sender {
        Some(sender) => sender.send(snapshot).is_ok(),
        None => false,
    }
}

/// One turn's command issuer, bound to its scope.
pub struct UiBridge {
    store: Arc<Store>,
    scope_id: String,
}

impl UiBridge {
    /// Builds the bridge for one scope.
    pub fn new(store: Arc<Store>, scope_id: impl Into<String>) -> Self {
        Self {
            store,
            scope_id: scope_id.into(),
        }
    }

    /// Emits one UI command and waits for the browser's snapshot.
    pub fn command(&self, action: &str, params: Value) -> Value {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let command_id = format!("ui-{}-{nanos:x}", std::process::id());
        let event = AgentEvent::UiCommand {
            command_id: command_id.clone(),
            action: action.to_owned(),
            params: params.clone(),
        };
        let stored = match self.store.append_agent_event(
            &self.scope_id,
            event.kind(),
            None,
            &event.payload().to_string(),
        ) {
            Ok(stored) => stored,
            Err(error) => {
                return json!({
                    "ok": false,
                    "action": action,
                    "error": format!("could not record the UI command: {error}"),
                })
            }
        };
        stream::publish(&stored);
        let (sender, receiver) = mpsc::channel();
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(command_id.clone(), sender);
        let outcome = receiver.recv_timeout(ACK_TIMEOUT);
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&command_id);
        match outcome {
            Ok(snapshot) => json!({
                "ok": true,
                "commandId": command_id,
                "action": action,
                "params": params,
                "snapshot": snapshot,
            }),
            Err(_) => json!({
                "ok": false,
                "commandId": command_id,
                "action": action,
                "params": params,
                "timedOut": true,
                "error": "the browser did not acknowledge the UI command in time",
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (std::path::PathBuf, Arc<Store>) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-ui-bridge-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session("/project/ui-bridge")
            .expect("session");
        store
            .open_agent_scope("s2", &session.id, 2, None, "build", "Scope")
            .expect("scope");
        (root, store)
    }

    #[test]
    fn an_acknowledgement_is_delivered_to_the_waiting_tool() {
        let (root, store) = store();
        let bridge = UiBridge::new(Arc::clone(&store), "s2");
        let handle =
            std::thread::spawn(move || bridge.command("navigate", json!({ "view": "graph" })));
        std::thread::sleep(Duration::from_millis(80));
        let command_id = store
            .list_agent_events("s2", 0)
            .expect("events")
            .into_iter()
            .find(|event| event.kind == "UiCommand")
            .and_then(|event| {
                serde_json::from_str::<Value>(&event.payload_json)
                    .ok()
                    .and_then(|payload| payload["commandId"].as_str().map(str::to_owned))
            })
            .expect("command id");
        assert!(reply(&command_id, json!({ "view": "graph" })));
        let result = handle.join().expect("tool thread");
        assert_eq!(result["ok"], true);
        assert_eq!(result["snapshot"]["view"], "graph");
        assert!(!reply(&command_id, json!({})));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_missing_acknowledgement_times_out_cleanly() {
        let (root, store) = store();
        let result = UiBridge::new(store, "s2").command("highlight", json!({}));
        assert_eq!(result["ok"], false);
        assert_eq!(result["timedOut"], true);
        let _ = std::fs::remove_dir_all(root);
    }
}
