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

## Phase 2 (next)
- [ ] LLM watcher wake in the persistent isolated session with Built-in + Code Mode
      plan, profile engine/model/thinking, allowlist + read-only enforcement, strict
      verdict parsing, `GET /api/scopes/{id}/findings`, wake only after sealed final,
      presence-aware countdown, auto-continue dispatch, multi-watcher veto, NDJSON parity
      (`PLAN-watcher-implementation.md`, drift D-74 remains open).

## Gates
- [x] fmt, workspace tests, UI tests/check/build, culture, VERIFY, ledger, PR.
