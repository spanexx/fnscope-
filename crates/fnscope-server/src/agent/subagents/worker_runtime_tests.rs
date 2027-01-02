//! Bounded-wait timeout coverage for durable worker control tools.

use super::*;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct BlockingBackend {
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl crate::assistant::AssistantBackend for BlockingBackend {
    fn answer(
        &self,
        _system: &str,
        _history: &[crate::assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        let (lock, ready) = &*self.release;
        let mut released = lock.lock().expect("release flag");
        while !*released {
            released = ready.wait(released).expect("release wait");
        }
        Ok("blocking reply".to_owned())
    }
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_owned(),
        args,
    }
}

#[test]
fn agent_wait_times_out_while_worker_is_still_running() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fnscope-worker-wait-{stamp}"));
    std::fs::create_dir_all(&root).expect("temp root");
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let project = root.to_string_lossy().to_string();
    let turn = store
        .create_turn(&project, "main", None, "human", "running")
        .expect("turn");
    let parent = store
        .get_or_create_assistant_session(&project)
        .expect("parent assistant session");
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let ctx = crate::agent::orchestrator_tools::OrchestratorTools {
        store: Arc::clone(&store),
        project_scope_id: project.clone(),
        session_id: parent.id.clone(),
        turn_id: Some(turn.id),
        scope_id: "s1".to_owned(),
        subagent: Some(Arc::new(SubagentRuntime {
            root: root.clone(),
            terminal: Arc::new(crate::terminal::SessionRegistry::new()),
            backend: Arc::new(BlockingBackend {
                release: Arc::clone(&release),
            }),
            system: "parent system".to_owned(),
            context: "parent context".to_owned(),
            cancel: fnscope_agent::CancelToken::new(),
            ui: Arc::new(crate::agent::ui_bridge::SseUiBridge::new(
                Arc::clone(&store),
                parent.id.clone(),
                "s1".to_owned(),
            )),
            rescan: None,
            mode: "build".to_owned(),
            access: "full".to_owned(),
            parent_seq: 1,
            parent_session_id: parent.id.clone(),
            project_scope_id: project,
        })),
    };
    let spawn = SubagentTool {
        name: "agent.spawn",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.spawn",
        json!({ "description": "Blocked worker", "prompt": "Hold the turn" }),
    ));
    assert!(spawn.ok, "{}", spawn.summary);
    let session_id = spawn.data["sessionId"].as_str().expect("id").to_owned();
    let wait = SubagentTool {
        name: "agent.wait",
        ctx: ctx.clone(),
    };
    let timed_out = wait.execute(&call(
        "agent.wait",
        json!({ "sessionId": session_id, "timeoutSeconds": 0 }),
    ));
    assert!(timed_out.ok, "{}", timed_out.summary);
    assert_eq!(timed_out.data["timedOut"], true);
    {
        let (lock, ready) = &*release;
        *lock.lock().expect("release flag") = true;
        ready.notify_all();
    }
    let finished = wait.execute(&call(
        "agent.wait",
        json!({ "sessionId": session_id, "timeoutSeconds": 5 }),
    ));
    assert!(finished.ok, "{}", finished.summary);
    assert_eq!(finished.data["timedOut"], false);
    assert_eq!(finished.data["status"], "idle");
    assert_eq!(finished.data["latestReply"], "blocking reply");
    let _ = std::fs::remove_dir_all(root);
}
