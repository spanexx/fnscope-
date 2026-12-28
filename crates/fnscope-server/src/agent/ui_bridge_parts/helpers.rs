use crate::agent::stream;
use async_trait::async_trait;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::core::*;
use super::runtime::*;

#[async_trait]
impl UiBridgeTransport for MockBridge {
    async fn execute(
        &self,
        command: UiCommand,
        _timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError> {
        let command_id = command_id_or_new(&command.command_id);
        let recorded = UiCommand {
            command_id: command_id.clone(),
            action: command.action.clone(),
            params: command.params.clone(),
        };
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(recorded);
        let response = self
            .responses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
            .ok_or_else(|| {
                BridgeError::Transport(format!(
                    "mock bridge has no scripted response for {}",
                    command.action
                ))
            })?;
        match response {
            MockResponse::WorkspaceSnapshot(snapshot) => Ok(UiCommandResult {
                ok: true,
                command_id,
                action: command.action,
                params: command.params,
                snapshot,
                image: None,
                data: None,
                timed_out: false,
                error: None,
            }),
            MockResponse::ImagePayload { snapshot, image } => Ok(UiCommandResult {
                ok: true,
                command_id,
                action: command.action,
                params: command.params,
                snapshot,
                image: Some(image),
                data: None,
                timed_out: false,
                error: None,
            }),
            MockResponse::DataPayload { snapshot, data } => Ok(UiCommandResult {
                ok: true,
                command_id,
                action: command.action,
                params: command.params,
                snapshot,
                image: None,
                data: Some(data),
                timed_out: false,
                error: None,
            }),
            MockResponse::BridgeTimeout => Ok(UiCommandResult {
                ok: false,
                command_id,
                action: command.action,
                params: command.params,
                snapshot: Value::Null,
                image: None,
                data: None,
                timed_out: true,
                error: Some("the UI did not acknowledge the UI command in time".to_owned()),
            }),
            MockResponse::BridgeError(message) => {
                Err(BridgeError::Transport(if message.trim().is_empty() {
                    "bridge_error".to_owned()
                } else {
                    message
                }))
            }
        }
    }
}

/// Native-event runtime adapter implemented by the Tauri desktop shell.
///
/// The trait keeps `TauriIpcBridge` independent of a concrete Tauri window
/// handle, so the same transport is testable in-process and can be composed at
/// runtime by any host that provides `emit`/`listen` events.
pub trait TauriIpcRuntime: Send + Sync {
    /// Emit one event payload to the webview.
    fn emit(&self, event: &str, payload: Value) -> Result<(), String>;
    /// Register one listener for an event emitted by the webview.
    fn listen(&self, event: &str, handler: Arc<dyn Fn(Value) + Send + Sync>) -> Result<(), String>;
}

/// Payload emitted over Tauri IPC for one frontend tool call.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TauriCommandPayload<'a> {
    pub(super) command_id: &'a str,
    pub(super) action: &'a str,
    pub(super) params: &'a Value,
}

/// Ack payload received over Tauri IPC from the webview.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TauriAckPayload {
    pub(super) command_id: String,
    #[serde(default)]
    pub(super) ok: Option<bool>,
    #[serde(default)]
    pub(super) snapshot: Option<Value>,
    #[serde(default)]
    pub(super) image: Option<UiImage>,
    #[serde(default)]
    pub(super) data: Option<Value>,
    #[serde(default)]
    pub(super) error: Option<String>,
}

pub(super) type TauriPending = Arc<Mutex<HashMap<String, mpsc::Sender<UiAck>>>>;

/// Tauri IPC event transport for [`UiBridgeTransport`].
///
/// Commands are emitted as `fnscope-ui-command` events and resolved by
/// `fnscope-ui-ack` events from the webview. It shares the exact same tool
/// handlers and dispatcher as [`SseUiBridge`]; only runtime composition picks
/// which transport a server instance uses.
pub struct TauriIpcBridge {
    pub(super) runtime: Arc<dyn TauriIpcRuntime>,
    pub(super) pending: TauriPending,
}

impl TauriIpcBridge {
    /// Registers the acknowledgement listener and returns the bridge.
    pub fn new(runtime: Arc<dyn TauriIpcRuntime>) -> Result<Self, BridgeError> {
        let pending: TauriPending = Arc::new(Mutex::new(HashMap::new()));
        let listener_pending = Arc::clone(&pending);
        runtime
            .listen(
                TAURI_UI_ACK_EVENT,
                Arc::new(move |payload| {
                    let Ok(ack) = serde_json::from_value::<TauriAckPayload>(payload) else {
                        return;
                    };
                    let sender = listener_pending
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .remove(&ack.command_id);
                    if let Some(sender) = sender {
                        let _ = sender.send(UiAck {
                            ok: ack.ok.unwrap_or(true),
                            snapshot: ack.snapshot.unwrap_or(Value::Null),
                            image: ack.image,
                            data: ack.data,
                            error: ack.error,
                        });
                    }
                }),
            )
            .map_err(BridgeError::Transport)?;
        Ok(Self { runtime, pending })
    }

    /// Runtime handle used by this bridge (useful for diagnostics/tests).
    pub fn runtime(&self) -> Arc<dyn TauriIpcRuntime> {
        Arc::clone(&self.runtime)
    }
}
