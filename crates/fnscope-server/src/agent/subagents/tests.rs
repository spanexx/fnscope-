use super::*;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture() -> (
    std::path::PathBuf,
    crate::agent::orchestrator_tools::OrchestratorTools,
) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fnscope-subagents-{stamp}"));
    std::fs::create_dir_all(&root).expect("temp root");
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let project = root.to_string_lossy().to_string();
    let turn = store
        .create_turn(&project, "main", None, "human", "running")
        .expect("turn");
    let ctx = crate::agent::orchestrator_tools::OrchestratorTools {
        store,
        project_scope_id: project,
        session_id: "as_parent".to_owned(),
        turn_id: Some(turn.id),
        scope_id: "s1".to_owned(),
        subagent: None,
    };
    (root, ctx)
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_owned(),
        args,
    }
}

#[test]
fn spawn_send_inspect_compact_and_close_keep_one_durable_session() {
    let (root, ctx) = fixture();
    let spawn = SubagentTool {
        name: "agent.spawn",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.spawn",
        json!({
            "description": "Auth audit",
            "prompt": "Inspect login flow",
            "subagentType": "explore"
        }),
    ));
    assert!(spawn.ok, "{}", spawn.summary);
    let session_id = spawn.data["sessionId"]
        .as_str()
        .expect("session id")
        .to_owned();
    assert_eq!(spawn.data["inheritsParentModel"], true);
    let session = ctx
        .store
        .get_agent_session(&ctx.project_scope_id, &session_id)
        .expect("get session")
        .expect("row");
    assert_eq!(session.session_kind, "subagent");
    assert_eq!(session.parent_session_id.as_deref(), Some("as_parent"));
    assert_eq!(session.interaction_mode, "read_only");
    assert_eq!(session.status, "running");

    let sent = SubagentTool {
        name: "agent.send",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.send",
        json!({ "sessionId": session_id, "message": "Also inspect logout" }),
    ));
    assert!(sent.ok, "{}", sent.summary);
    let inspected = SubagentTool {
        name: "agent.inspect",
        ctx: ctx.clone(),
    }
    .execute(&call("agent.inspect", json!({ "sessionId": session_id })));
    assert!(inspected.ok);
    assert_eq!(
        inspected.data["messages"].as_array().map(Vec::len),
        Some(2),
        "initial prompt + follow-up stay in the same session"
    );

    let compacted = SubagentTool {
        name: "agent.compact",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.compact",
        json!({ "sessionId": session_id, "summary": "Auth flow checklist" }),
    ));
    assert!(compacted.ok, "{}", compacted.summary);
    let journal = ctx
        .store
        .list_durability_journal(ctx.turn_id.as_deref().expect("turn id"))
        .expect("journal");
    assert!(journal.iter().any(|entry| entry.kind == "subagent_compact"));
    let closed = SubagentTool {
        name: "agent.close",
        ctx: ctx.clone(),
    }
    .execute(&call("agent.close", json!({ "sessionId": session_id })));
    assert!(closed.ok, "{}", closed.summary);
    let closed_row = ctx
        .store
        .get_agent_session(&ctx.project_scope_id, &session_id)
        .expect("get")
        .expect("row");
    assert_eq!(closed_row.status, "cancelled");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn spawn_resolves_profile_skill_mix_and_enforces_concurrency_lease() {
    let (root, ctx) = fixture();
    let stored = ctx
        .store
        .create_global_skill("Review Safety", "Global review", "Check every boundary.")
        .expect("global skill");
    let profile = ctx
        .store
        .create_worker_profile(&fnscope_store::WorkerProfile {
            id: String::new(),
            name: "Solo Reviewer".to_owned(),
            description: "Single slot reviewer".to_owned(),
            instructions: "Be concise and precise.".to_owned(),
            subagent_type: "explore".to_owned(),
            model: "review-model".to_owned(),
            thinking: "high".to_owned(),
            skills: vec!["review-safety".to_owned()],
            allowed_tools: vec!["workspace.read_file".to_owned()],
            max_concurrent: 1,
            builtin: false,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .expect("profile");
    let spawn = SubagentTool {
        name: "agent.spawn",
        ctx: ctx.clone(),
    };
    let first = spawn.execute(&call(
        "agent.spawn",
        json!({
            "description": "Boundary check",
            "prompt": "Review the boundary layers",
            "profile": profile.id,
        }),
    ));
    assert!(first.ok, "{}", first.summary);
    assert_eq!(first.data["profileId"], profile.id);
    assert_eq!(first.data["kind"], "subagent");
    assert_eq!(first.data["interactionMode"], "read_only");
    assert_eq!(first.data["model"], "review-model");
    assert_eq!(first.data["thinking"], "high");
    assert_eq!(first.data["skills"][0]["id"], stored.id);
    assert_eq!(first.data["skills"][0]["source"], "global");
    assert_eq!(first.data["maxConcurrent"], 1);
    let first_id = first.data["sessionId"].as_str().expect("id").to_owned();
    let assignment = ctx
        .store
        .get_worker_assignment(&first_id)
        .expect("assignment")
        .expect("row");
    assert_eq!(assignment.profile_id, profile.id);
    assert_eq!(assignment.skills.len(), 1);
    assert_eq!(
        assignment.allowed_tools,
        vec!["workspace.read_file".to_owned()]
    );
    assert_eq!(assignment.instructions, "Be concise and precise.");

    let second = spawn.execute(&call(
        "agent.spawn",
        json!({
            "description": "Second slot",
            "prompt": "Should be capped",
            "profile": profile.id,
        }),
    ));
    assert!(!second.ok, "second worker must hit the concurrency cap");
    assert!(
        second.summary.contains("concurrency limit"),
        "{}",
        second.summary
    );
    assert_eq!(ctx.store.count_active_worker_leases().expect("leases"), 1);

    let paused = SubagentTool {
        name: "agent.pause",
        ctx: ctx.clone(),
    }
    .execute(&call("agent.pause", json!({ "sessionId": first_id })));
    assert!(paused.ok, "{}", paused.summary);
    assert!(ctx.store.worker_is_paused(&first_id).expect("paused"));
    let resumed = SubagentTool {
        name: "agent.resume",
        ctx: ctx.clone(),
    }
    .execute(&call("agent.resume", json!({ "sessionId": first_id })));
    assert!(resumed.ok, "{}", resumed.summary);
    assert!(!ctx.store.worker_is_paused(&first_id).expect("resumed"));
    let closed = SubagentTool {
        name: "agent.close",
        ctx: ctx.clone(),
    }
    .execute(&call("agent.close", json!({ "sessionId": first_id })));
    assert!(closed.ok, "{}", closed.summary);
    assert_eq!(ctx.store.count_active_worker_leases().expect("leases"), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn worker_history_keeps_only_delivered_worker_messages() {
    let record =
        |id: &str, sender: &str, text: &str, status: &str| fnscope_store::SubagentMessageRecord {
            id: id.to_owned(),
            project_scope_id: "/project".to_owned(),
            parent_session_id: "parent".to_owned(),
            child_session_id: "child".to_owned(),
            turn_id: None,
            sender: sender.to_owned(),
            text: text.to_owned(),
            status: status.to_owned(),
            created_at: "2027-01-02T00:00:00Z".to_owned(),
            delivered_at: None,
        };
    let messages = vec![
        record("m1", "parent", "First task", "delivered"),
        record("m2", "subagent", "First reply", "delivered"),
        record("m3", "parent", "Current task", "delivered"),
        record("m4", "parent", "Queued next", "queued"),
    ];
    let history = worker::worker_history(&messages, "m3");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].role, "user");
    assert_eq!(history[0].content, "First task");
    assert_eq!(history[1].role, "assistant");
    assert_eq!(history[1].content, "First reply");
}

#[derive(Clone)]
struct WorkerTestBackend {
    calls: Arc<std::sync::Mutex<Vec<(String, Vec<crate::assistant::AssistantMessage>, String)>>>,
    tag: String,
}

impl crate::assistant::AssistantBackend for WorkerTestBackend {
    fn answer(
        &self,
        _system: &str,
        history: &[crate::assistant::AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        let turn = {
            let mut calls = self.calls.lock().expect("calls");
            calls.push((self.tag.clone(), history.to_vec(), prompt.to_owned()));
            calls.len()
        };
        Ok(format!("{} reply #{turn}", self.tag))
    }

    fn worker_backend(
        &self,
        model: Option<&str>,
        thinking: Option<&str>,
    ) -> Option<Arc<dyn crate::assistant::AssistantBackend>> {
        if model.is_none() && thinking.is_none() {
            return None;
        }
        Some(Arc::new(Self {
            calls: Arc::clone(&self.calls),
            tag: format!(
                "{}/{}",
                model.unwrap_or("inherited"),
                thinking.unwrap_or("inherited")
            ),
        }))
    }
}

#[test]
fn worker_runs_with_own_history_model_backend_and_bounded_wait() {
    let (root, mut ctx) = fixture();
    let parent_assistant = ctx
        .store
        .get_or_create_assistant_session(&ctx.project_scope_id)
        .expect("parent assistant session");
    let parent_assistant_id = parent_assistant.id.clone();
    ctx.session_id = parent_assistant_id.clone();
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let backend: Arc<dyn crate::assistant::AssistantBackend> = Arc::new(WorkerTestBackend {
        calls: Arc::clone(&calls),
        tag: "parent".to_owned(),
    });
    let store = Arc::clone(&ctx.store);
    let runtime = Arc::new(SubagentRuntime {
        root: root.clone(),
        terminal: Arc::new(crate::terminal::SessionRegistry::new()),
        backend,
        system: "parent system".to_owned(),
        context: "parent context".to_owned(),
        cancel: fnscope_agent::CancelToken::new(),
        ui: Arc::new(crate::agent::ui_bridge::SseUiBridge::new(
            Arc::clone(&store),
            parent_assistant_id.clone(),
            "s1".to_owned(),
        )),
        rescan: None,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        parent_seq: 1,
        parent_session_id: parent_assistant_id,
        project_scope_id: ctx.project_scope_id.clone(),
    });
    ctx.subagent = Some(runtime);
    let spawn = SubagentTool {
        name: "agent.spawn",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.spawn",
        json!({
            "description": "Independent worker",
            "prompt": "First task",
            "model": "worker-model",
            "thinking": "high"
        }),
    ));
    assert!(spawn.ok, "{}", spawn.summary);
    let session_id = spawn.data["sessionId"].as_str().expect("id").to_owned();
    let wait = SubagentTool {
        name: "agent.wait",
        ctx: ctx.clone(),
    };
    let first = wait.execute(&call(
        "agent.wait",
        json!({ "sessionId": session_id, "timeoutSeconds": 5 }),
    ));
    assert!(first.ok, "{}", first.summary);
    assert_eq!(first.data["timedOut"], false);
    assert_eq!(first.data["status"], "idle");
    assert_eq!(first.data["latestReply"], "worker-model/high reply #1");
    {
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "worker-model/high");
        assert!(calls[0].1.is_empty(), "first turn has no prior history");
        assert!(calls[0].2.contains("First task"));
    }

    let sent = SubagentTool {
        name: "agent.send",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.send",
        json!({ "sessionId": session_id, "message": "Second task" }),
    ));
    assert!(sent.ok, "{}", sent.summary);
    let second = wait.execute(&call(
        "agent.wait",
        json!({ "sessionId": session_id, "timeoutSeconds": 5 }),
    ));
    assert!(second.ok, "{}", second.summary);
    assert_eq!(second.data["timedOut"], false);
    assert_eq!(second.data["latestReply"], "worker-model/high reply #2");
    let calls = calls.lock().expect("calls");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].1.len(), 2, "second turn sees its own transcript");
    assert_eq!(calls[1].1[0].role, "user");
    assert_eq!(calls[1].1[0].content, "First task");
    assert_eq!(calls[1].1[1].role, "assistant");
    assert_eq!(calls[1].1[1].content, "worker-model/high reply #1");
    assert!(calls[1].2.contains("Second task"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn dangling_subagent_rows_park_as_suspended_on_recovery() {
    let (root, ctx) = fixture();
    let spawn = SubagentTool {
        name: "agent.spawn",
        ctx: ctx.clone(),
    }
    .execute(&call(
        "agent.spawn",
        json!({ "description": "Worker", "prompt": "Do work" }),
    ));
    assert!(spawn.ok);
    let session_id = spawn.data["sessionId"].as_str().expect("id").to_owned();
    let changed = suspend_dangling_sessions(&ctx.store, &ctx.project_scope_id);
    assert_eq!(changed, 1);
    let row = ctx
        .store
        .get_agent_session(&ctx.project_scope_id, &session_id)
        .expect("get")
        .expect("row");
    assert_eq!(row.status, "suspended");
    let _ = std::fs::remove_dir_all(root);
}
