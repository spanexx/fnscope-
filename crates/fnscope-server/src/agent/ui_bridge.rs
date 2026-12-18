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
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a tool waits for the browser acknowledgement.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(6);
/// Tauri event emitted by [`TauriIpcBridge`] for one frontend tool call.
pub const TAURI_UI_COMMAND_EVENT: &str = "fnscope-ui-command";
/// Tauri event emitted by the desktop webview with one acknowledgement.
pub const TAURI_UI_ACK_EVENT: &str = "fnscope-ui-ack";

/// Generates a process-unique command id when a caller left it empty.
fn command_id_or_new(raw: &str) -> String {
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
    session_id: String,
    scope_id: String,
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

    fn emit(&self, action: &str, params: Value, command_id: String) -> Result<(), BridgeError> {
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
    responses: Mutex<VecDeque<MockResponse>>,
    calls: Mutex<Vec<UiCommand>>,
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
struct TauriCommandPayload<'a> {
    command_id: &'a str,
    action: &'a str,
    params: &'a Value,
}

/// Ack payload received over Tauri IPC from the webview.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TauriAckPayload {
    command_id: String,
    #[serde(default)]
    ok: Option<bool>,
    #[serde(default)]
    snapshot: Option<Value>,
    #[serde(default)]
    image: Option<UiImage>,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    error: Option<String>,
}

type TauriPending = Arc<Mutex<HashMap<String, mpsc::Sender<UiAck>>>>;

/// Tauri IPC event transport for [`UiBridgeTransport`].
///
/// Commands are emitted as `fnscope-ui-command` events and resolved by
/// `fnscope-ui-ack` events from the webview. It shares the exact same tool
/// handlers and dispatcher as [`SseUiBridge`]; only runtime composition picks
/// which transport a server instance uses.
pub struct TauriIpcBridge {
    runtime: Arc<dyn TauriIpcRuntime>,
    pending: TauriPending,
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

#[async_trait]
impl UiBridgeTransport for TauriIpcBridge {
    async fn execute(
        &self,
        command: UiCommand,
        timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError> {
        let command_id = command_id_or_new(&command.command_id);
        let (sender, receiver) = mpsc::channel();
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(command_id.clone(), sender);
        let payload = serde_json::to_value(TauriCommandPayload {
            command_id: &command_id,
            action: &command.action,
            params: &command.params,
        })
        .map_err(|error| BridgeError::Transport(format!("invalid Tauri command: {error}")))?;
        if let Err(error) = self.runtime.emit(TAURI_UI_COMMAND_EVENT, payload) {
            self.pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&command_id);
            return Err(BridgeError::Transport(error));
        }
        let outcome = receiver.recv_timeout(timeout);
        self.pending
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
                error: Some(
                    "the desktop webview did not acknowledge the UI command in time".to_owned(),
                ),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (std::path::PathBuf, Arc<Store>, String) {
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
        (root, store, session.id)
    }

    #[test]
    fn an_acknowledgement_is_delivered_to_the_waiting_tool() {
        let (root, store, session_id) = store();
        let bridge = SseUiBridge::new(Arc::clone(&store), session_id.clone(), "s2");
        let handle =
            std::thread::spawn(move || bridge.command("navigate", json!({ "view": "graph" })));
        std::thread::sleep(Duration::from_millis(80));
        let command_id = store
            .list_agent_events(&session_id, "s2", 0)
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
        let (root, store, session_id) = store();
        let result = SseUiBridge::new(store, session_id, "s2").command("highlight", json!({}));
        assert_eq!(result["ok"], false);
        assert_eq!(result["timedOut"], true);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_async_transport_returns_a_typed_timeout() {
        let (root, store, session_id) = store();
        let bridge = SseUiBridge::new(store, session_id, "s2");
        let result = pollster::block_on(bridge.execute(
            UiCommand::new("ui.selectBlock", json!({})),
            Duration::from_millis(5),
        ))
        .expect("transport");
        assert!(!result.ok);
        assert!(result.timed_out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn mock_bridge_scripts_snapshots_images_data_timeouts_errors_and_history() {
        let bridge = MockBridge::new([
            MockResponse::snapshot(json!({ "view": "node" })),
            MockResponse::image(json!({ "view": "node" }), "image/jpeg", "/9j/AAAA"),
            MockResponse::data(
                json!({ "terminal": { "open": true } }),
                json!({ "tail": "hello" }),
            ),
            MockResponse::timeout(),
            MockResponse::error("bridge_error: desktop disconnected"),
        ]);
        let snapshot = pollster::block_on(bridge.execute(
            UiCommand::new("ui.switchView", json!({ "view": "node" })),
            Duration::from_secs(1),
        ))
        .expect("snapshot");
        assert!(snapshot.ok);
        assert_eq!(snapshot.snapshot["view"], "node");

        let image = pollster::block_on(bridge.execute(
            UiCommand::new("ui.captureViewport", json!({})),
            Duration::from_secs(1),
        ))
        .expect("image");
        assert_eq!(image.image.expect("image").mime, "image/jpeg");

        let data = pollster::block_on(bridge.execute(
            UiCommand::new("terminal.read", json!({ "sessionId": "term-1" })),
            Duration::from_secs(1),
        ))
        .expect("data");
        assert_eq!(data.data.expect("data")["tail"], "hello");

        let timeout = pollster::block_on(bridge.execute(
            UiCommand::new("ui.selectBlock", json!({})),
            Duration::from_secs(1),
        ))
        .expect("timeout result");
        assert!(!timeout.ok);
        assert!(timeout.timed_out);

        let failed = pollster::block_on(bridge.execute(
            UiCommand::new("ui.focusBlock", json!({})),
            Duration::from_secs(1),
        ));
        assert!(matches!(failed, Err(BridgeError::Transport(_))));

        assert_eq!(
            bridge.called_actions(),
            vec![
                "ui.switchView",
                "ui.captureViewport",
                "terminal.read",
                "ui.selectBlock",
                "ui.focusBlock"
            ]
        );
        assert_eq!(bridge.commands().len(), 5);
        assert_eq!(bridge.calls()[0].params["view"], "node");
    }

    #[derive(Default)]
    struct FakeTauriRuntime {
        emitted: Mutex<Vec<(String, Value)>>,
        listeners: Mutex<HashMap<String, Arc<dyn Fn(Value) + Send + Sync>>>,
        emit_error: Mutex<Option<String>>,
    }

    impl FakeTauriRuntime {
        fn ack(&self, payload: Value) {
            let handler = self
                .listeners
                .lock()
                .expect("listeners")
                .get(TAURI_UI_ACK_EVENT)
                .cloned()
                .expect("ack listener registered");
            handler(payload);
        }

        fn last_command(&self) -> Value {
            self.emitted
                .lock()
                .expect("emitted")
                .iter()
                .rev()
                .find(|(event, _)| event == TAURI_UI_COMMAND_EVENT)
                .map(|(_, payload)| payload.clone())
                .expect("command emitted")
        }
    }

    impl TauriIpcRuntime for FakeTauriRuntime {
        fn emit(&self, event: &str, payload: Value) -> Result<(), String> {
            if let Some(error) = self.emit_error.lock().expect("error").clone() {
                return Err(error);
            }
            self.emitted
                .lock()
                .expect("emitted")
                .push((event.to_owned(), payload));
            Ok(())
        }

        fn listen(
            &self,
            event: &str,
            handler: Arc<dyn Fn(Value) + Send + Sync>,
        ) -> Result<(), String> {
            self.listeners
                .lock()
                .expect("listeners")
                .insert(event.to_owned(), handler);
            Ok(())
        }
    }

    #[test]
    fn tauri_ipc_bridge_emits_command_events_and_resolves_native_acks() {
        let runtime = Arc::new(FakeTauriRuntime::default());
        let bridge = Arc::new(
            TauriIpcBridge::new(Arc::clone(&runtime) as Arc<dyn TauriIpcRuntime>).expect("bridge"),
        );
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            pollster::block_on(worker.execute(
                UiCommand::new("ui.selectBlock", json!({ "kind": "schema", "id": "Order" })),
                Duration::from_secs(2),
            ))
            .expect("native result")
        });
        for _ in 0..100 {
            if !runtime.emitted.lock().expect("emitted").is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let emitted = runtime.last_command();
        let command_id = emitted["commandId"]
            .as_str()
            .expect("command id")
            .to_owned();
        assert_eq!(emitted["action"], "ui.selectBlock");
        assert_eq!(emitted["params"]["id"], "Order");
        runtime.ack(json!({
            "commandId": command_id,
            "ok": true,
            "snapshot": { "view": "node" },
            "data": { "status": "done" },
            "image": { "mime": "image/jpeg", "data": "/9j/AAAA" }
        }));
        let result = handle.join().expect("worker");
        assert!(result.ok);
        assert_eq!(result.snapshot["view"], "node");
        assert_eq!(result.data.expect("data")["status"], "done");
        assert_eq!(result.image.expect("image").mime, "image/jpeg");
    }

    #[test]
    fn tauri_ipc_bridge_times_out_and_reports_transport_errors() {
        let runtime = Arc::new(FakeTauriRuntime::default());
        let bridge = TauriIpcBridge::new(runtime as Arc<dyn TauriIpcRuntime>).expect("bridge");
        let timeout = pollster::block_on(bridge.execute(
            UiCommand::new("ui.switchView", json!({})),
            Duration::from_millis(5),
        ))
        .expect("timeout");
        assert!(!timeout.ok);
        assert!(timeout.timed_out);

        let broken = Arc::new(FakeTauriRuntime::default());
        *broken.emit_error.lock().expect("error") = Some("no webview".to_owned());
        let bridge = TauriIpcBridge::new(broken as Arc<dyn TauriIpcRuntime>).expect("bridge");
        let failed = pollster::block_on(bridge.execute(
            UiCommand::new("ui.switchView", json!({})),
            Duration::from_millis(5),
        ));
        assert!(matches!(failed, Err(BridgeError::Transport(message)) if message == "no webview"));
    }
}
