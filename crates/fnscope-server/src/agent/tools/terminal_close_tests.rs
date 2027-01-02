use super::*;
use crate::terminal::lifecycle::LifecyclePolicy;
use crate::terminal::session::{CreateRequest, SessionStatus};
use serde_json::json;
use std::time::Duration;

fn sleep_command() -> &'static str {
    if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    }
}

fn live_registry() -> Arc<SessionRegistry> {
    Arc::new(SessionRegistry::with_policy(LifecyclePolicy {
        agent_exited_ttl: Duration::from_secs(30),
        user_exited_ttl: Duration::from_secs(30),
        sweep_interval: Duration::from_secs(30),
    }))
}

#[test]
fn terminal_close_kills_the_session_and_removes_its_tab() {
    let registry = live_registry();
    let view = registry
        .create(CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some(sleep_command().to_owned()),
            cwd: None,
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        })
        .expect("session");
    let session = registry.get(&view.id).expect("live session");
    let result = TerminalCloseTool::new(Arc::clone(&registry)).execute(&ToolCall {
        id: "close-1".to_owned(),
        name: "terminal.close".to_owned(),
        args: json!({ "sessionId": view.id.clone() }),
    });
    assert!(result.ok, "{}", result.summary);
    assert_eq!(result.data["closed"], true);
    assert_eq!(result.data["sessionId"], view.id);
    assert_eq!(result.data["owner"], "agent");
    assert!(session.is_done());
    assert_eq!(session.status(), SessionStatus::Exited);
    assert!(registry.get(&view.id).is_none());
}

#[test]
fn terminal_close_rejects_missing_and_unknown_sessions() {
    let registry = live_registry();
    let tool = TerminalCloseTool::new(registry);
    let missing = tool.execute(&ToolCall {
        id: "close-1".to_owned(),
        name: "terminal.close".to_owned(),
        args: json!({}),
    });
    assert!(!missing.ok);
    assert!(missing.summary.contains("sessionId is required"));
    let unknown = tool.execute(&ToolCall {
        id: "close-2".to_owned(),
        name: "terminal.close".to_owned(),
        args: json!({ "sessionId": "term-missing" }),
    });
    assert!(!unknown.ok);
    assert!(unknown.summary.contains("unknown terminal session"));
}

#[test]
fn terminal_close_spec_requires_session_id() {
    let registry = live_registry();
    let spec = TerminalCloseTool::new(registry).spec();
    assert_eq!(spec.name, "terminal.close");
    assert_eq!(spec.parameters["required"], json!(["sessionId"]));
    assert_eq!(spec.parameters["properties"]["sessionId"]["type"], "string");
}
