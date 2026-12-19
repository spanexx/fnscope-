# Watchers plan (Phases 4-6 of the session-tree prompt)

Status: planned for the next stack item on `feature/session-tree-watchers`.
This PR delivers Phases 1-3 (session tree, read-only sub-agent viewer, orchestrator
guidance).

## Schema 27 (additive)

- `watcher_profiles(id TEXT PK, name, enabled, engine_id, model, thinking,
  instructions, allowed_tools_json, mode, countdown_seconds, presence_aware,
  max_consecutive_turns, session_policy, created_at, updated_at)`
- `watcher_scope_state(project_scope_id, watcher_id, enabled, last_session_id,
  consecutive_turns, last_finding, updated_at, PRIMARY KEY(project_scope_id, watcher_id))`
- `open_findings(project_scope_id, watcher_id, finding_key, severity, title, detail,
  created_at, resolved_at, PRIMARY KEY(project_scope_id, watcher_id, finding_key))`

Each watcher's persistent engine session is an `agent_sessions` row with
`session_kind = "watcher"`, `owner_key = "watcher:<profile id>"`,
`interaction_mode = "supervised"`, and one `engine_sessions` binding per engine.

## Runtime

- Wake on `ScopeSealed { reason: "final" }` plus `session.idle`, one decision per event.
- Presence-aware countdown (default 20 s) cancelled by composer activity pings, a user
  cancel, or `WorkspaceInvalidated`; the UI posts an activity ping on typing/focus.
- Modes: `nudge` stages `nextPrompt` in the composer; `audit_only` records findings;
  `auto_continue` dispatches through the normal `POST /api/scopes/{id}/assistant`
  route into the main orchestrator session with `origin: "watcher:<id>"`.
- Hard stops: `max_consecutive_turns`, repeated `ActionFailed`, watcher `halt`,
  `goal.proposeEdit` attempts, and Pause/Take over always wake the human.
- Multi-watcher: run sequentially; an Auditor `halt` vetoes any Conductor `continue`.
- Deterministic pre-checks run before any LLM wake (empty schemas, missing
  back-relations, draft/schema mismatches, recent failures) and join the digest.
- Read-only enforcement: MCP tools filtered to `allowed_tools` and native
  `bash/edit/write/patch` denied through the adapter's per-session permission config;
  a watcher prompt that targets a mutating tool is rejected by the policy gate.
- `fnscope-agent-v1` gains `capabilities.subagents`, `allowedTools`, `readOnly`,
  `parentSessionId`, `parentActionId` and sub-agent lifecycle events.

## UI

- Watcher settings drawer (profile CRUD, engine/model/thinking, instructions,
  allowed tools with mutating tools locked, Reset session).
- Supervisor strip in the assistant panel with status, `Run check now`, the countdown
  bar and Pause/Cancel/Run now; watcher-injected turns are visibly marked.
- Findings list fed by `open_findings` so compaction never hides them.

## Gates

Same command lane as this PR; each phase compiles and passes its own tests before
the next begins.
