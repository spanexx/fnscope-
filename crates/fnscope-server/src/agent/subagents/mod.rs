//! Durable, steerable sub-agent sessions (agent.spawn/send/inspect/compact/close).
//!
//! Each sub-agent is a real `agent_sessions` row with a durable message queue.
//! A worker drains queued messages one turn at a time; follow-ups sent while it
//! runs are picked up after the current turn instead of being lost.

mod spawn_config;
#[cfg(test)]
mod tests;
mod tool_control;
mod view;
mod worker;
#[cfg(test)]
#[path = "worker_runtime_tests.rs"]
mod worker_runtime_tests;
use view::session_view;
pub use worker::{suspend_all, suspend_dangling_sessions};

/// Cancels live worker loops for the supplied sub-agent session ids.
pub(crate) fn cancel_worker_sessions(session_ids: &[String]) -> usize {
    let tokens: Vec<CancelToken> = {
        let map = workers()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        session_ids
            .iter()
            .filter_map(|id| map.get(id).cloned())
            .collect()
    };
    let count = tokens.len();
    for token in tokens {
        token.cancel();
    }
    count
}

/// Descendant sub-agent session ids below one assistant session in a project.
pub(crate) fn descendant_session_ids(
    store: &Store,
    project_scope_id: &str,
    parent_session_id: &str,
) -> Vec<String> {
    let Ok(rows) = store.list_agent_sessions(project_scope_id) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    let mut frontier = vec![parent_session_id.to_owned()];
    while let Some(parent) = frontier.pop() {
        for row in &rows {
            if row.parent_session_id.as_deref() == Some(parent.as_str()) && !ids.contains(&row.id) {
                ids.push(row.id.clone());
                frontier.push(row.id.clone());
            }
        }
    }
    ids
}

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use fnscope_agent::{CancelToken, Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};
use fnscope_store::{AgentSession, Store};
use serde_json::{json, Value};

use crate::agent::ui_bridge::UiBridgeTransport;
use crate::assistant::AssistantBackend;

static WORKERS: OnceLock<Mutex<HashMap<String, CancelToken>>> = OnceLock::new();
static ACTIVE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static SUBAGENT_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) fn workers() -> &'static Mutex<HashMap<String, CancelToken>> {
    WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn active_workers() -> &'static Mutex<HashSet<String>> {
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Runtime pieces a sub-agent worker borrows from its parent turn.
pub struct SubagentRuntime {
    pub root: PathBuf,
    pub terminal: Arc<crate::terminal::SessionRegistry>,
    pub backend: Arc<dyn AssistantBackend>,
    pub system: String,
    pub context: String,
    pub cancel: CancelToken,
    pub ui: Arc<dyn UiBridgeTransport>,
    pub rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
    pub mode: String,
    pub access: String,
    pub parent_seq: i64,
    pub parent_session_id: String,
    pub project_scope_id: String,
}

fn text_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Registers the durable sub-agent control tools for one Project Conductor turn.
pub fn register(
    registry: &mut ToolRegistry,
    ctx: crate::agent::orchestrator_tools::OrchestratorTools,
) {
    if ctx.subagent.is_none() {
        return;
    }
    for name in [
        "agent.spawn",
        "agent.send",
        "agent.inspect",
        "agent.wait",
        "agent.compact",
        "agent.pause",
        "agent.resume",
        "agent.close",
    ] {
        registry.register(Box::new(SubagentTool {
            name,
            ctx: ctx.clone(),
        }));
    }
}

struct SubagentTool {
    name: &'static str,
    ctx: crate::agent::orchestrator_tools::OrchestratorTools,
}

impl Tool for SubagentTool {
    fn spec(&self) -> ToolSpec {
        match self.name {
            "agent.spawn" => ToolSpec {
                name: self.name.to_owned(),
                description: "Spawn a durable sub-agent session with an initial task. It inherits \
                    the parent model/thinking by default and stays steerable with agent.send."
                    .to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "description": { "type": "string" },
                        "prompt": { "type": "string" },
                        "subagentType": { "type": "string", "enum": ["explore", "plan", "build"] },
                        "profile": { "type": "string" },
                        "skills": { "type": "array", "items": { "type": "string" } },
                        "model": { "type": "string" },
                        "thinking": { "type": "string" }
                    },
                    "required": ["description", "prompt"],
                    "additionalProperties": false
                }),
            },
            "agent.send" => ToolSpec::object(
                self.name,
                "Send a follow-up message to a durable sub-agent session.",
                &[("sessionId", "string", true), ("message", "string", true)],
            ),
            "agent.inspect" => ToolSpec::object(
                self.name,
                "Inspect one sub-agent session, its durable messages, scorecard and current state.",
                &[("sessionId", "string", true)],
            ),
            "agent.wait" => ToolSpec {
                name: self.name.to_owned(),
                description: "Wait up to a bounded timeout for a durable sub-agent to finish its \
                    queued work and return its latest reply."
                    .to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "timeoutSeconds": { "type": "number" }
                    },
                    "required": ["sessionId"],
                    "additionalProperties": false
                }),
            },
            "agent.compact" => ToolSpec::object(
                self.name,
                "Record a compaction checkpoint for a sub-agent session.",
                &[("sessionId", "string", true), ("summary", "string", false)],
            ),
            "agent.pause" => ToolSpec::object(
                self.name,
                "Pause a sub-agent session and release its worker lease.",
                &[("sessionId", "string", true)],
            ),
            "agent.resume" => ToolSpec::object(
                self.name,
                "Resume a paused sub-agent session and process queued work when capacity exists.",
                &[("sessionId", "string", true)],
            ),
            _ => ToolSpec::object(
                self.name,
                "Close a sub-agent session and cancel its active work.",
                &[("sessionId", "string", true)],
            ),
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        match self.name {
            "agent.spawn" => self.spawn(call),
            "agent.send" => self.send(call),
            "agent.inspect" => self.inspect(call),
            "agent.wait" => self.wait(call),
            "agent.compact" => self.compact(call),
            "agent.pause" => self.pause(call),
            "agent.resume" => self.resume(call),
            _ => self.close(call),
        }
    }
}

impl SubagentTool {
    fn spawn(&self, call: &ToolCall) -> ToolResult {
        let Some(description) = text_arg(call, "description") else {
            return ToolResult::failed("agent.spawn requires description");
        };
        let Some(prompt) = text_arg(call, "prompt") else {
            return ToolResult::failed("agent.spawn requires prompt");
        };
        let config = match spawn_config::resolve(&self.ctx, &call.args) {
            Ok(config) => config,
            Err(error) => return ToolResult::failed(error),
        };
        let kind = config.kind;
        let now = chrono::Utc::now().to_rfc3339();
        let counter = SUBAGENT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let owner_key = format!("subagent:{}-{counter}", std::process::id());
        let interaction_mode = if kind == "build" {
            "supervised"
        } else {
            "read_only"
        };
        let session = AgentSession {
            id: String::new(),
            project_scope_id: self.ctx.project_scope_id.clone(),
            session_kind: "subagent".to_owned(),
            parent_session_id: Some(self.ctx.session_id.clone()),
            parent_action_id: Some(call.id.clone()),
            owner_key: Some(owner_key),
            engine_id: "builtin".to_owned(),
            external_session_id: None,
            event_scope_id: format!("s{}.{}", self.parent_seq(), counter),
            label: description.chars().take(160).collect(),
            interaction_mode: interaction_mode.to_owned(),
            model: config.model,
            thinking: config.thinking,
            status: "running".to_owned(),
            created_at: now.clone(),
            updated_at: now,
        };
        let session = match self.ctx.store.register_agent_session(&session) {
            Ok(session) => session,
            Err(error) => {
                return ToolResult::failed(format!("could not register sub-agent: {error}"))
            }
        };
        let lease = match self.ctx.store.acquire_worker_lease(
            &session.id,
            &self.ctx.project_scope_id,
            config.max_concurrent,
        ) {
            Ok(lease) => lease,
            Err(error) => {
                let _ = self.ctx.store.update_agent_session(
                    &self.ctx.project_scope_id,
                    &session.id,
                    Some("cancelled"),
                    None,
                    None,
                    None,
                );
                return ToolResult::failed(format!("could not acquire worker lease: {error}"));
            }
        };
        let message = match self.ctx.store.enqueue_subagent_message(
            &self.ctx.project_scope_id,
            &self.ctx.session_id,
            &session.id,
            self.ctx.turn_id.as_deref(),
            "parent",
            &prompt,
        ) {
            Ok(message) => message,
            Err(error) => {
                let _ = self.ctx.store.release_worker_lease(&session.id);
                return ToolResult::failed(format!("could not queue sub-agent prompt: {error}"));
            }
        };
        if let Err(error) = self.ctx.store.create_worker_assignment(
            &session.id,
            &self.ctx.project_scope_id,
            &config.profile_id,
            &config.instructions,
            &config.allowed_tools,
            &config.skills,
            &lease.lease_key,
        ) {
            let _ = self.ctx.store.release_worker_lease(&session.id);
            return ToolResult::failed(format!("could not record worker assignment: {error}"));
        }
        if let Err(error) = self.ensure_worker(&session.id) {
            return ToolResult::failed(error);
        }
        ToolResult::done(
            format!("Spawned sub-agent: {description}"),
            json!({
                "sessionId": session.id,
                "messageId": message.id,
                "kind": session.session_kind,
                "label": session.label,
                "status": "running",
                "interactionMode": session.interaction_mode,
                "model": session.model,
                "thinking": session.thinking,
                "profileId": config.profile_id,
                "skills": config.skills,
                "maxConcurrent": config.max_concurrent,
                "leaseKey": lease.lease_key,
                "inheritsParentModel": session.model.is_none(),
            }),
        )
    }

    fn parent_seq(&self) -> i64 {
        self.ctx
            .subagent
            .as_ref()
            .map(|runtime| runtime.parent_seq)
            .unwrap_or(0)
    }

    fn session(&self, session_id: &str) -> Option<AgentSession> {
        self.ctx
            .store
            .get_agent_session(&self.ctx.project_scope_id, session_id)
            .ok()
            .flatten()
    }

    fn ensure_worker(&self, session_id: &str) -> Result<(), String> {
        let Some(runtime) = self.ctx.subagent.clone() else {
            return Ok(());
        };
        if worker::is_active(session_id) {
            return Ok(());
        }
        let lease = self
            .ctx
            .store
            .active_worker_lease(session_id)
            .map_err(|error| format!("could not inspect worker lease: {error}"))?;
        if lease.is_none() {
            let max_concurrent =
                spawn_config::max_concurrent_for_session(&self.ctx.store, session_id);
            self.ctx
                .store
                .acquire_worker_lease(session_id, &self.ctx.project_scope_id, max_concurrent)
                .map_err(|error| format!("worker concurrency limit: {error}"))?;
        }
        worker::spawn_worker(
            Arc::clone(&self.ctx.store),
            self.ctx.project_scope_id.clone(),
            self.ctx.session_id.clone(),
            session_id.to_owned(),
            runtime,
        );
        Ok(())
    }
}
