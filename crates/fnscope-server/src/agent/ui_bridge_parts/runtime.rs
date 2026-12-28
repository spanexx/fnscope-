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
use super::helpers::*;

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
    use super::super::*;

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
