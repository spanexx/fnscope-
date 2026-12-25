# IMPL — persistent read-only watchers (Phase 4)

Pack: `watcher-orchestration`
Route: feature-pipeline
Worktree: `feature/watcher-orchestration` (stacked on `feature/session-tree-watchers`)
Contract: `docs/contract/rust-api.md` §53

## Phase 1a — Store (schema 27) [delegated: store slice]
- [x] `STORE_SCHEMA_VERSION = 27`; `watcher_profiles`, `watcher_scope_state`, `open_findings`
      with the documented keys, indexes and project cleanup.
- [x] `WatcherProfile`, `WatcherScopeState`, `OpenFinding` types.
- [x] Profile CRUD, scope enable/list/get, findings upsert/list/resolve.
- [x] Tests: profile round-trip and update, scope enable idempotent, findings upsert by key
      and resolve, project cleanup.

## Phase 1b — Server deterministic check [server slice]
- [x] `watchers.rs`: `parse_verdict` (lenient JSON), `run_checks(store, scope, profile) ->
      WatcherRun` covering empty schemas, dangling/inverse schema relations, draft edges to
      unknown targets, recent `ActionFailed` rows, unreviewed graph changes and active
      annotations.
- [x] Routes: profiles CRUD, scoped watcher list/enable, run, reset.
- [x] Run stores findings, updates the scope state `last_finding`, returns
      `{ ok, verdict, rationale, nextPrompt?, findings, sessionId }`.
- [x] Tests: a project with an empty schema and a dangling draft edge yields `halt` with
      both findings; a clean project yields `complete`; findings persist and resolve.

## Phase 1c — UI [delegated: UI slice]
- [x] `ui/src/assistant/watcher.ts` pure helpers (verdict label/tone, finding summary,
      staging text) + tests.
- [x] AI Settings watcher tab: profile list/create/edit/delete, allowed-tool checkboxes
      with mutating tools locked, Reset session.
- [x] Supervisor strip in the assistant panel: enabled watchers, Run check now, verdict
      and findings, Stage prompt (fills the composer, never sends).

## Hardening and Phase 0.6 (feature/watcher-hardening)
- [x] Phase 0.1-0.5 read-only hardening: canonical mutability classifier, MCP route
      permission gate, fail-closed approvals, per-session allowlist + hard read-only,
      Code Mode manifest filtering, contract §32 and drift D-69..D-73/D-78..D-86 closed.
- [x] Phase 0.6 annotation notes (locked decision): `annotation.note` creates open agent
      annotations; `annotation.setStatus` and owner-scoped `annotation.markInProgress`
      move only agent-authored active notes between `open` and `in_progress`; humans keep
      resolve/dismiss; UI labels `Agent note`; contract §49 and drift D-76 resolved.
- [x] Phase 1 schema 28 multi-owner sessions: `assistant_sessions.owner_key`, unique
      `(scope_id, owner_key)`, v27 migration to `main`, owner-aware store APIs, watcher
      reset deletes its owner session; contract §28.1a/§53; drift D-74 narrowed to Phase 2.

## Phase 2 — Built-in LLM wake
- [x] Deterministic `run_checks` first, then one bounded Built-in turn through `agent::run`
      in `plan` mode, `limited` access, hard read-only, profile allowlist (empty ->
      no-tools sentinel), profile engine/model/thinking and standing instructions in the
      ambient system slot.
- [x] Persistent `watcher:<id>` assistant session + mapped `agent_sessions` row; `session_id`
      persisted on scope state; reset deletes both assistant and agent rows.
- [x] Strict/lenient verdict parsing (`continue|nudge|halt|complete`); malformed reply and
      failed turn halt with `watcher-malformed-verdict` / `watcher-turn-failed`; non-builtin
      engine and missing backend fail closed (`watcher-engine-blocked` /
      `watcher-model-unavailable`) with no model call.
- [x] `GET /api/scopes/{id}/findings` with optional `?watcher=`; findings persist across
      reload.
- [x] Automatic wake only after clean `ScopeSealed { reason: "final" }`; never on cancel,
      error, step limit or `session.idle`; `maxConsecutiveTurns` enforced
      (`watcher-turn-limit`, no model spend, no turn counted); human activity resets streak.
- [x] UI: persisted findings loaded/displayed, refreshed after run; `continue` verdict
      shown; Stage enabled only with non-empty `nextPrompt` (`complete`/`audit_only` never
      stage); nothing auto-sends.
- [x] Tests: store `delete_agent_session_by_owner`; server scripted-backend integration
      tests (wake once on final, turn cap, malformed/failed halt, findings persistence,
      read-only/allowlist denial, blocked engine/model, reset clears sessions); UI helper
      and API tests.
- [x] Contract §53 updated; drift D-74 resolved.
- Later phases (not this item): OpenCode isolation (Phase 3), presence-aware countdown,
      auto-continue dispatch (Phase 4), multi-watcher veto and NDJSON parity (Phase 5).

## Gates
- [x] fmt, workspace tests, UI tests/check/build, culture, VERIFY, ledger, PR.
