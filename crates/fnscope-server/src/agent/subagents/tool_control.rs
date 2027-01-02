//! Worker control tool methods split from the sub-agent module to stay under the cap.

use std::time::{Duration, Instant};

use fnscope_agent::{ToolCall, ToolResult};
use serde_json::{json, Value};

use super::{session_view, text_arg, worker, SubagentTool};

impl SubagentTool {
    pub(super) fn send(&self, call: &ToolCall) -> ToolResult {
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
                if let Err(error) = self.ensure_worker(&session.id) {
                    return ToolResult::failed(error);
                }
                ToolResult::done(
                    format!("Sent message to sub-agent {}", session.label),
                    json!({ "sessionId": session.id, "messageId": message.id, "status": "queued" }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not queue message: {error}")),
        }
    }

    pub(super) fn inspect(&self, call: &ToolCall) -> ToolResult {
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
                "assignment": self.ctx.store.get_worker_assignment(&session.id).ok().flatten(),
            }),
        )
    }

    pub(super) fn wait(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.wait requires sessionId");
        };
        let Some(mut session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        if session.session_kind != "subagent" {
            return ToolResult::failed(format!("session {session_id} is not a sub-agent"));
        }
        let timeout_seconds = call
            .args
            .get("timeoutSeconds")
            .and_then(Value::as_f64)
            .unwrap_or(30.0)
            .clamp(0.0, 300.0);
        let deadline = Instant::now() + Duration::from_secs_f64(timeout_seconds);
        let mut timed_out = false;
        loop {
            if session.status != "running" && !worker::is_active(&session.id) {
                break;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            let Some(next) = self.session(&session_id) else {
                return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
            };
            session = next;
        }
        let messages = self
            .ctx
            .store
            .list_subagent_messages(&session.id)
            .unwrap_or_default();
        let replies: Vec<&str> = messages
            .iter()
            .filter(|message| message.sender == "subagent")
            .map(|message| message.text.as_str())
            .collect();
        let latest_reply = replies.last().map(|text| (*text).to_owned());
        let summary = if timed_out {
            format!(
                "Waited {:.2}s for sub-agent {}; still {}.",
                timeout_seconds, session.label, session.status
            )
        } else {
            format!(
                "Sub-agent {} finished with status {}{}.",
                session.label,
                session.status,
                latest_reply
                    .as_deref()
                    .map(|reply| format!(": {reply}"))
                    .unwrap_or_default()
            )
        };
        ToolResult::done(
            summary,
            json!({
                "sessionId": session.id,
                "session": session_view(&session),
                "status": session.status,
                "timedOut": timed_out,
                "active": worker::is_active(&session.id),
                "latestReply": latest_reply,
                "replyCount": replies.len(),
            }),
        )
    }

    pub(super) fn compact(&self, call: &ToolCall) -> ToolResult {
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

    pub(super) fn close(&self, call: &ToolCall) -> ToolResult {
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
        let _ = self
            .ctx
            .store
            .set_worker_assignment_status(&session.id, "closed");
        let _ = self.ctx.store.release_worker_lease(&session.id);
        ToolResult::done(
            format!("Closed sub-agent {}", session.label),
            json!({ "sessionId": session.id, "status": "cancelled" }),
        )
    }

    pub(super) fn pause(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.pause requires sessionId");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        if session.session_kind != "subagent" {
            return ToolResult::failed(format!("session {session_id} is not a sub-agent"));
        }
        match self.ctx.store.set_worker_paused(&session.id, true) {
            Ok(true) => {}
            Ok(false) => {
                return ToolResult::failed(format!("unknown sub-agent assignment: {}", session.id))
            }
            Err(error) => return ToolResult::failed(format!("could not pause worker: {error}")),
        }
        worker::cancel_session(&session.id);
        let _ = self.ctx.store.update_agent_session(
            &self.ctx.project_scope_id,
            &session.id,
            Some("paused"),
            None,
            None,
            None,
        );
        ToolResult::done(
            format!("Paused sub-agent {}", session.label),
            json!({
                "sessionId": session.id,
                "status": "paused",
                "assignment": self.ctx.store.get_worker_assignment(&session.id).ok().flatten(),
            }),
        )
    }

    pub(super) fn resume(&self, call: &ToolCall) -> ToolResult {
        let Some(session_id) = text_arg(call, "sessionId") else {
            return ToolResult::failed("agent.resume requires sessionId");
        };
        let Some(session) = self.session(&session_id) else {
            return ToolResult::failed(format!("unknown sub-agent session: {session_id}"));
        };
        if session.session_kind != "subagent" {
            return ToolResult::failed(format!("session {session_id} is not a sub-agent"));
        }
        if let Err(error) = self.ctx.store.set_worker_paused(&session.id, false) {
            return ToolResult::failed(format!("could not resume worker: {error}"));
        }
        let _ = self.ctx.store.update_agent_session(
            &self.ctx.project_scope_id,
            &session.id,
            Some("idle"),
            None,
            None,
            None,
        );
        if let Err(error) = self.ensure_worker(&session.id) {
            return ToolResult::failed(error);
        }
        ToolResult::done(
            format!("Resumed sub-agent {}", session.label),
            json!({
                "sessionId": session.id,
                "status": "active",
                "assignment": self.ctx.store.get_worker_assignment(&session.id).ok().flatten(),
            }),
        )
    }
}
