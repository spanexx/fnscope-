//! Durable, steerable sub-agent sessions (agent.spawn/send/inspect/compact/close).
//!
//! Each sub-agent is a real `agent_sessions` row with a durable message queue.
//! A worker drains queued messages one turn at a time; follow-ups sent while it
//! runs are picked up after the current turn instead of being lost.

#[cfg(test)]
mod tests;
mod worker;
pub use worker::suspend_all;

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
        "agent.compact",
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
                "Inspect one sub-agent session, its durable messages and current state.",
                &[("sessionId", "string", true)],
            ),
            "agent.compact" => ToolSpec::object(
                self.name,
                "Record a compaction checkpoint for a sub-agent session.",
                &[("sessionId", "string", true), ("summary", "string", false)],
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
            "agent.compact" => self.compact(call),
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
        let kind = text_arg(call, "subagentType").unwrap_or_else(|| "build".to_owned());
        if !matches!(kind.as_str(), "explore" | "plan" | "build") {
            return ToolResult::failed(format!("unknown subagentType: {kind}"));
        }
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
            model: text_arg(call, "model"),
            thinking: text_arg(call, "thinking"),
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
                return ToolResult::failed(format!("could not queue sub-agent prompt: {error}"))
            }
        };
        self.ensure_worker(&session.id);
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
                "inheritsParentModel": session.model.is_none(),
            }),
        )
    }

    fn send(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.send requires sessionId");
        };
        let Some(message) = text_arg(call, "message") else {
            return ToolResult::failed("agent.send requires message");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        if session.session_kind != "subagent" {
            return ToolResult::failed(format!("session {session_id} is not a sub-agent"));
        }
        if session.status == "cancelled" {
            return ToolResult::failed(format!("sub-agent {session_id} is closed"));
        }
        match self.ctx.store.enqueue_subagent_message(
            &self.ctx.project_scope_id,
            &self.ctx.session_id,
            &session.id,
            self.ctx.turn_id.as_deref(),
            "parent",
            &message,
        ) {
            Ok(message) => {
                self.ensure_worker(&session.id);
                ToolResult::done(
                    format!("Sent message to sub-agent {}", session.label),
                    json!({ "sessionId": session.id, "messageId": message.id, "status": "queued" }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not queue message: {error}")),
        }
    }

    fn inspect(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.inspect requires sessionId");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        let messages = match self.ctx.store.list_subagent_messages(&session.id) {
            Ok(messages) => messages,
            Err(error) => {
                return ToolResult::failed(format!("could not read sub-agent messages: {error}"))
            }
        };
        let rows: Vec<Value> = messages
            .into_iter()
            .map(|message| {
                json!({
                    "id": message.id,
                    "sender": message.sender,
                    "text": message.text,
                    "status": message.status,
                    "turnId": message.turn_id,
                    "createdAt": message.created_at,
                    "deliveredAt": message.delivered_at,
                })
            })
            .collect();
        ToolResult::done(
            format!(
                "Inspected sub-agent {} ({} messages)",
                session.label,
                rows.len()
            ),
            json!({
                "session": session_view(&session),
                "messages": rows,
                "active": worker::is_active(&session.id),
            }),
        )
    }

    fn compact(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.compact requires sessionId");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        let messages = self
            .ctx
            .store
            .list_subagent_messages(&session.id)
            .unwrap_or_default();
        let summary = text_arg(call, "summary").unwrap_or_else(|| {
            format!(
                "Compacted sub-agent {} with {} durable messages.",
                session.label,
                messages.len()
            )
        });
        let _ = self.ctx.store.append_durability_journal(
            &self.ctx.project_scope_id,
            Some(&self.ctx.session_id),
            self.ctx.turn_id.as_deref().unwrap_or(&session.id),
            "subagent_compact",
            "completed",
            &json!({
                "sessionId": session.id,
                "summary": summary,
                "messageCount": messages.len(),
            }),
        );
        let _ = self.ctx.store.update_agent_session(
            &self.ctx.project_scope_id,
            &session.id,
            Some("idle"),
            None,
            None,
            None,
        );
        ToolResult::done(
            format!("Compacted sub-agent {}", session.label),
            json!({ "sessionId": session.id, "compacted": true, "summary": summary }),
        )
    }

    fn close(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.close requires sessionId");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        if session.session_kind != "subagent" {
            return ToolResult::failed(format!("session {session_id} is not a sub-agent"));
        }
        worker::cancel_session(&session.id);
        if let Err(error) = self.ctx.store.update_agent_session(
            &self.ctx.project_scope_id,
            &session.id,
            Some("cancelled"),
            None,
            None,
            None,
        ) {
            return ToolResult::failed(format!("could not close sub-agent: {error}"));
        }
        ToolResult::done(
            format!("Closed sub-agent {}", session.label),
            json!({ "sessionId": session.id, "status": "cancelled" }),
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

    fn ensure_worker(&self, session_id: &str) {
        let Some(runtime) = self.ctx.subagent.clone() else {
            return;
        };
        worker::spawn_worker(
            Arc::clone(&self.ctx.store),
            self.ctx.project_scope_id.clone(),
            self.ctx.session_id.clone(),
            session_id.to_owned(),
            runtime,
        );
    }
}

fn session_view(session: &AgentSession) -> Value {
    json!({
        "id": session.id,
        "projectScopeId": session.project_scope_id,
        "sessionKind": session.session_kind,
        "parentSessionId": session.parent_session_id,
        "parentActionId": session.parent_action_id,
        "ownerKey": session.owner_key,
        "engineId": session.engine_id,
        "externalSessionId": session.external_session_id,
        "eventScopeId": session.event_scope_id,
        "label": session.label,
        "interactionMode": session.interaction_mode,
        "model": session.model,
        "thinking": session.thinking,
        "status": session.status,
        "createdAt": session.created_at,
        "updatedAt": session.updated_at,
    })
}

/// Parks running sub-agent rows in one project scope.
///
/// Startup uses the store-wide sweep; this scoped helper stays for targeted
/// recovery tests and callers that already know the scope.
pub fn suspend_dangling_sessions(store: &Store, project_scope_id: &str) -> usize {
    let Ok(rows) = store.list_agent_sessions(project_scope_id) else {
        return 0;
    };
    let mut changed = 0;
    for row in rows {
        if row.session_kind == "subagent" && row.status == "running" {
            if store
                .update_agent_session(
                    project_scope_id,
                    &row.id,
                    Some("suspended"),
                    None,
                    None,
                    None,
                )
                .is_ok()
            {
                changed += 1;
            }
        }
    }
    changed
}
