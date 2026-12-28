use crate::agent::stream;
use async_trait::async_trait;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::helpers::*;
use super::runtime::*;

/// How long a tool waits for the browser acknowledgement.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(6);
/// Tauri event emitted by [`TauriIpcBridge`] for one frontend tool call.
pub const TAURI_UI_COMMAND_EVENT: &str = "fnscope-ui-command";
/// Tauri event emitted by the desktop webview with one acknowledgement.
pub const TAURI_UI_ACK_EVENT: &str = "fnscope-ui-ack";

/// Generates a process-unique command id when a caller left it empty.
pub(super) fn command_id_or_new(raw: &str) -> String {
    if !raw.trim().is_empty() {
        return raw.to_owned();
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("ui-{}-{nanos:x}", std::process::id())
}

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

impl std::fmt::Display for BridgeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(message) => write!(formatter, "bridge_error: {message}"),
        }
    }
}

impl std::error::Error for BridgeError {}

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

pub(super) fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<UiAck>>> {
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
    pub(super) store: Arc<Store>,
    pub(super) session_id: String,
    pub(super) scope_id: String,
}

/// Historical name kept for tests and small embeddings.
pub type UiBridge = SseUiBridge;

impl SseUiBridge {
    /// Builds the SSE bridge for one scope.
    pub fn new(
        store: Arc<Store>,
        session_id: impl Into<String>,
        scope_id: impl Into<String>,
    ) -> Self {
        Self {
            store,
            session_id: session_id.into(),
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

    pub(super) fn emit(
        &self,
        action: &str,
        params: Value,
        command_id: String,
    ) -> Result<(), BridgeError> {
        let event = AgentEvent::UiCommand {
            command_id,
            action: action.to_owned(),
            params,
        };
        let stored = self
            .store
            .append_agent_event(
                &self.session_id,
                &self.scope_id,
                event.kind(),
                None,
                &event.payload().to_string(),
            )
            .map_err(|error| {
                BridgeError::Transport(format!("could not record the UI command: {error}"))
            })?;
        stream::publish(&self.session_id, &stored);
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
        let command_id = command_id_or_new(&command.command_id);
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

/// One scripted response consumed by [`MockBridge`].
#[derive(Clone, Debug, PartialEq)]
pub enum MockResponse {
    /// Successful acknowledgement carrying a refreshed workspace snapshot.
    WorkspaceSnapshot(Value),
    /// Successful acknowledgement carrying a snapshot and captured image bytes.
    ImagePayload { snapshot: Value, image: UiImage },
    /// Successful acknowledgement carrying a snapshot and structured data.
    DataPayload { snapshot: Value, data: Value },
    /// Simulated acknowledgement timeout (`bridge_timeout`).
    BridgeTimeout,
    /// Simulated transport failure (`bridge_error`).
    BridgeError(String),
}

impl MockResponse {
    /// Successful text/snapshot acknowledgement.
    pub fn snapshot(snapshot: Value) -> Self {
        Self::WorkspaceSnapshot(snapshot)
    }

    /// Successful acknowledgement with one captured image.
    pub fn image(snapshot: Value, mime: impl Into<String>, data: impl Into<String>) -> Self {
        Self::ImagePayload {
            snapshot,
            image: UiImage {
                mime: mime.into(),
                data: data.into(),
            },
        }
    }

    /// Successful acknowledgement with structured data such as terminal output.
    pub fn data(snapshot: Value, data: Value) -> Self {
        Self::DataPayload { snapshot, data }
    }

    /// Simulated timeout.
    pub fn timeout() -> Self {
        Self::BridgeTimeout
    }

    /// Simulated transport failure.
    pub fn error(message: impl Into<String>) -> Self {
        Self::BridgeError(message.into())
    }
}

/// Deterministic in-process bridge for headless agent contract tests.
///
/// Responses are consumed in script order and every emitted `UiCommand` is
/// recorded so tests can assert the exact frontend calls without a server,
/// browser, SSE connection or Tauri runtime.
#[derive(Default)]
pub struct MockBridge {
    pub(super) responses: Mutex<VecDeque<MockResponse>>,
    pub(super) calls: Mutex<Vec<UiCommand>>,
}

impl MockBridge {
    /// Builds a bridge with a scripted response queue.
    pub fn new(responses: impl IntoIterator<Item = MockResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Appends one scripted response to the queue.
    pub fn push(&self, response: MockResponse) {
        self.responses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(response);
    }

    /// Returns every command the agent emitted, in order.
    pub fn calls(&self) -> Vec<UiCommand> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Alias for [`Self::calls`] for call-history assertions.
    pub fn commands(&self) -> Vec<UiCommand> {
        self.calls()
    }

    /// Convenience assertion helper: emitted tool names in call order.
    pub fn called_actions(&self) -> Vec<String> {
        self.calls().into_iter().map(|call| call.action).collect()
    }
}
