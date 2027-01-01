use super::*;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn task_tool_completion_finalizes_child_agent_session() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "fnscope-opencode-task-child-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("temp dir");
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let assistant = store
        .get_or_create_assistant_session(&root.to_string_lossy())
        .expect("assistant session");
    let mut emitter = Emitter::new(Arc::clone(&store), assistant.id.clone(), "s2".to_owned());
    let mut state = TurnState::new(HashSet::new());
    state.project_scope_id = "project-test".to_owned();
    let input = json!({
        "description": "Run tsc and jest",
        "prompt": "Run the checks",
        "subagentType": "build"
    });
    let running = json!({
        "type": "tool",
        "tool": "task",
        "callID": "call_1",
        "state": {
            "status": "running",
            "input": input.clone(),
            "metadata": { "sessionId": "ses_child" }
        }
    });
    state.observe_tool_part("msg_1", &running, &mut emitter);
    let rows = store
        .list_agent_sessions("project-test")
        .expect("sessions after spawn");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].session_kind, "subagent");
    assert_eq!(rows[0].status, "running");

    let completed = json!({
        "type": "tool",
        "tool": "task",
        "callID": "call_1",
        "state": {
            "status": "completed",
            "input": input.clone(),
            "metadata": { "sessionId": "ses_child" },
            "output": "checks passed"
        }
    });
    state.observe_tool_part("msg_1", &completed, &mut emitter);
    let rows = store
        .list_agent_sessions("project-test")
        .expect("sessions after completion");
    assert_eq!(
        rows[0].status, "completed",
        "a finished task tool must not leave the sub-agent row running"
    );
    let _ = std::fs::remove_dir_all(root);
}
