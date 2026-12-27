# PRD-TRD — session tree, read-only sub-agent visibility and orchestrator mode

Pack: `session-tree-watchers`
Route: feature-pipeline
GRILL: `docs/features/session-tree-watchers/GRILL-session-tree-watchers.txt`
Contract: `docs/contract/rust-api.md` §52

## Outcome

One fnscope-owned session tree per project (`main`, `subagent`, `watcher`), a read-only
viewer for any session inside the existing assistant drawer renderer, server-enforced
read-only for sub-agent sessions, and capability-gated orchestrator guidance.

## Behavior

- A project lists its sessions with kind, parent, owner, engine, external id, label,
  interaction mode, model, status and timestamps.
- The drawer can open a non-main session: a sticky header shows
  `Orchestrator › Sub-agent: <label>`, sibling pills switch sessions, Back returns to
  the orchestrator, and the composer is replaced by a read-only banner.
- `POST /api/scopes/{id}/assistant` with `targetSessionId` is rejected 403 for a
  `subagent` (and for a `watcher` in this PR, since no watcher runner exists yet).
- OpenCode child parts are forwarded into the parent turn tagged as sub-agent events;
  cancelling the parent aborts its children.
- The main assistant's shared guidance names the direct path (tiny edits) and the
  orchestrator path (planned/large work) only when the engine can spawn sub-agents.

## Store (schema 26)

```rust
pub const STORE_SCHEMA_VERSION: i64 = 26;

pub struct AgentSession {
    pub id: String,                  // fs_<hex>
    pub project_scope_id: String,
    pub session_kind: String,         // main | subagent | watcher
    pub parent_session_id: Option<String>,
    pub parent_action_id: Option<String>,
    pub owner_key: Option<String>,    // watcher:<profile_id>
    pub engine_id: String,
    pub external_session_id: Option<String>,
    pub event_scope_id: String,       // s4 or s2.1, the agent_events scope
    pub label: String,
    pub interaction_mode: String,     // interactive | read_only | supervised
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub status: String,               // running | idle | completed | failed | cancelled
    pub created_at: String,
    pub updated_at: String,
}

pub fn register_agent_session(&self, session: &AgentSession) -> Result<AgentSession>;
pub fn list_agent_sessions(&self, project_scope_id: &str) -> Result<Vec<AgentSession>>;
pub fn get_agent_session(&self, project_scope_id: &str, id: &str) -> Result<Option<AgentSession>>;
pub fn update_agent_session(&self, project_scope_id: &str, id: &str,
    status: Option<&str>, label: Option<&str>,
    external_session_id: Option<&str>, event_scope_id: Option<&str>) -> Result<()>;
```

Table `agent_sessions(id TEXT PRIMARY KEY, project_scope_id TEXT NOT NULL, session_kind
TEXT NOT NULL, parent_session_id TEXT, parent_action_id TEXT, owner_key TEXT,
engine_id TEXT NOT NULL, external_session_id TEXT, event_scope_id TEXT NOT NULL,
label TEXT NOT NULL DEFAULT '', interaction_mode TEXT NOT NULL, model TEXT,
thinking TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT
NULL)` with an index on project_scope_id and a unique partial index on
`(project_scope_id, owner_key) WHERE owner_key IS NOT NULL`. Registering an existing
`(project_scope_id, owner_key)` updates that row instead of duplicating it.

## Server

- `AgentSessionView` camelCase + `GET /api/scopes/{id}/sessions` ->
  `{ sessions: AgentSessionView[] }`.
- `GET /api/scopes/{id}/sessions/{session_id}/events` -> the existing
  `ScopeEventsResponse` projection for the session's `event_scope_id` (404 for an
  unknown session); optional `?scopeId=s<N>` targets an earlier archived turn scope in
  that owner session and `?after=<seq>` filters by event seq.
- `AssistantRequest.targetSessionId?: String`; subagent/watcher -> HTTP 403
  `{ok:false,error}`, unknown -> 404, main -> normal.
- `EngineCapabilities.subagents: bool` (default false) in the manifest and catalog.
- `agent/guidance.rs` orchestrator section, capability-gated.
- OpenCode: a completed/started `task` tool part with `state.metadata.sessionId`
  registers a subagent row (parent action id = tool call id, event scope
  `s<N>.<k>`); events from a registered child session are forwarded as normal events
  whose payload keeps `actorKind: "subagent"`; on cancel the child sessions linked to
  the turn are aborted through the client.

## UI

- `ui/src/assistant/sessionViewer.ts` (pure): builds the breadcrumb, sibling list and
  read-only decision from the session list.
- `AssistantPanel`: selected session state; when set, render that session's events
  with the existing scope renderer, a sticky header, Back and sibling pills; watcher
  sessions instead render their full archived owner transcript (messages and each
  turn's `s<seq>` trace) and seal terminal turns/sessions. The composer is replaced by
  the banner for `read_only` sessions.
- `api.ts`: `fetchAgentSessions`, `fetchSessionEvents`.
- The five `ViewId` values are untouched.

## Non-goals

- Watcher profiles, timers, auto-continuation and multi-watcher veto (Phases 4-6,
  next stack item).
- No OpenCode-only UI state; a missing capability degrades to no sub-agent buttons.
