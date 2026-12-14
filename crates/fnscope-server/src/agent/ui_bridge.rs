//! Server-owned UI command bridge.
//!
//! A frontend tool arms one command, the browser executes it and posts an
//! acknowledgement with its refreshed screen snapshot, and the tool returns that
//! snapshot as its observation. Transport is a trait so SSE/HTTP can be replaced
//! with Tauri IPC or a headless mock without touching the agent loop.

use crate::agent::stream;
use async_trait::async_trait;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a tool waits for the browser acknowledgement.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(6);

/// One command sent to the WebView/browser.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCommand {
    /// Correlates the command with its acknowledgement.
    pub command_id: String,
    /// Tool name, for example `ui.selectBlock` or `app.navigate`.
    pub action: String,
    /// Tool arguments, forwarded unchanged.
    pub params: Value,
}

impl UiCommand {
    /// Build a command; the transport fills an empty id.
    pub fn new(action: impl Into<String>, params: Value) -> Self {
        Self {
            command_id: String::new(),
            action: action.into(),
            params,
        }
    }
}

/// One captured image returned in a UI acknowledgement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiImage {
    /// MIME type such as `image/jpeg`.
    pub mime: String,
    /// Base64-encoded image bytes, without a data-URL prefix.
    pub data: String,
}

/// One UI acknowledgement delivered to the waiting tool.
#[derive(Clone, Debug, PartialEq)]
pub struct UiAck {
    /// True when the browser applied the command.
    pub ok: bool,
    /// Refreshed screen snapshot.
    pub snapshot: Value,
    /// Optional captured image payload.
    pub image: Option<UiImage>,
    /// Optional structured payload such as terminal output.
    pub data: Option<Value>,
    /// Optional failure message.
    pub error: Option<String>,
}

impl UiAck {
    /// Build a successful text/snapshot acknowledgement.
    pub fn ok(snapshot: Value) -> Self {
        Self {
            ok: true,
            snapshot,
            image: None,
            data: None,
            error: None,
        }
    }
}

/// Typed result of one UI command.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCommandResult {
    /// True only after a successful acknowledgement arrived.
    pub ok: bool,
    /// Command id used on the wire.
    pub command_id: String,
    /// Tool/action name.
    pub action: String,
    /// Original arguments.
    pub params: Value,
    /// Screen snapshot returned by the browser.
    pub snapshot: Value,
    /// Optional image content returned by the browser.
    pub image: Option<UiImage>,
    /// Optional structured payload returned by the browser.
    pub data: Option<Value>,
    /// True when the bounded wait expired.
    pub timed_out: bool,
    /// Transport, handler or timeout message.
    pub error: Option<String>,
}

/// Transport-level failure; timeout is normally represented in the result so the
/// tool can return a normal failed observation.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeError {
    /// The command could not be emitted/recorded at all.
    Transport(String),
}

/// One decoupled UI execution transport.
#[async_trait]
pub trait UiBridgeTransport: Send + Sync {
    /// Emit one command and wait for the frontend acknowledgement.
    async fn execute(
        &self,
        command: UiCommand,
        timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError>;
}

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<UiAck>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<UiAck>>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolves one command with a plain snapshot; false when unknown or expired.
pub fn reply(command_id: &str, snapshot: Value) -> bool {
    reply_ack(command_id, UiAck::ok(snapshot))
}

/// Resolves one command with its full typed acknowledgement.
pub fn reply_ack(command_id: &str, ack: UiAck) -> bool {
    let sender = pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(command_id);
    match sender {
        Some(sender) => sender.send(ack).is_ok(),
        None => false,
    }
}

/// SSE + `POST ui-ack` transport for one turn/scope.
pub struct SseUiBridge {
    store: Arc<Store>,
    scope_id: String,
}

/// Historical name kept for tests and small embeddings.
pub type UiBridge = SseUiBridge;

impl SseUiBridge {
    /// Builds the SSE bridge for one scope.
    pub fn new(store: Arc<Store>, scope_id: impl Into<String>) -> Self {
        Self {
            store,
            scope_id: scope_id.into(),
        }
    }

    /// Blocking form used by the legacy `Tool` adapters and its tests.
    pub fn command(&self, action: &str, params: Value) -> Value {
        match pollster::block_on(self.execute(UiCommand::new(action, params), ACK_TIMEOUT)) {
            Ok(result) if result.ok => json!({
                "ok": true,
                "commandId": result.command_id,
                "action": result.action,
                "params": result.params,
                "snapshot": result.snapshot,
                "image": result.image,
                "data": result.data,
            }),
            Ok(result) => json!({
                "ok": false,
                "commandId": result.command_id,
                "action": result.action,
                "params": result.params,
                "timedOut": result.timed_out,
                "error": result.error.unwrap_or_else(|| "the UI command failed".to_owned()),
            }),
            Err(BridgeError::Transport(error)) => json!({
                "ok": false,
                "action": action,
                "error": error,
            }),
        }
    }

    fn emit(&self, action: &str, params: Value, command_id: String) -> Result<(), BridgeError> {
        let event = AgentEvent::UiCommand {
            command_id,
            action: action.to_owned(),
            params,
        };
        let stored = self
            .store
            .append_agent_event(
                &self.scope_id,
                event.kind(),
                None,
                &event.payload().to_string(),
            )
            .map_err(|error| {
                BridgeError::Transport(format!("could not record the UI command: {error}"))
            })?;
        stream::publish(&stored);
        Ok(())
    }
}

#[async_trait]
impl UiBridgeTransport for SseUiBridge {
    async fn execute(
        &self,
        command: UiCommand,
        timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError> {
        let command_id = if command.command_id.trim().is_empty() {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            format!("ui-{}-{nanos:x}", std::process::id())
        } else {
            command.command_id.clone()
        };
        let (sender, receiver) = mpsc::channel();
        // Register before emitting: the browser may acknowledge as soon as the
        // SSE frame arrives, and a late insert would turn a valid ack into a timeout.
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(command_id.clone(), sender);
        if let Err(error) = self.emit(&command.action, command.params.clone(), command_id.clone()) {
            pending()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&command_id);
            return Err(error);
        }
        let outcome = receiver.recv_timeout(timeout);
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&command_id);
        Ok(match outcome {
            Ok(ack) => UiCommandResult {
                ok: ack.ok,
                command_id,
                action: command.action,
                params: command.params,
                snapshot: ack.snapshot,
                image: ack.image,
                data: ack.data,
                timed_out: false,
                error: ack.error,
            },
            Err(_) => UiCommandResult {
                ok: false,
                command_id,
                action: command.action,
                params: command.params,
                snapshot: Value::Null,
                image: None,
                data: None,
                timed_out: true,
                error: Some("the browser did not acknowledge the UI command in time".to_owned()),
            },
        })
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
        let bridge = SseUiBridge::new(Arc::clone(&store), "s2");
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
        let result = SseUiBridge::new(store, "s2").command("highlight", json!({}));
        assert_eq!(result["ok"], false);
        assert_eq!(result["timedOut"], true);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_async_transport_returns_a_typed_timeout() {
        let (root, store) = store();
        let bridge = SseUiBridge::new(store, "s2");
        let result = pollster::block_on(bridge.execute(
            UiCommand::new("ui.selectBlock", json!({})),
            Duration::from_millis(5),
        ))
        .expect("transport");
        assert!(!result.ok);
        assert!(result.timed_out);
        let _ = std::fs::remove_dir_all(root);
    }
}
