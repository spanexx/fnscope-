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
