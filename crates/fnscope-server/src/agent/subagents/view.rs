//! JSON view helpers for durable worker sessions.

use fnscope_store::AgentSession;
use serde_json::{json, Value};

pub(super) fn session_view(session: &AgentSession) -> Value {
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
