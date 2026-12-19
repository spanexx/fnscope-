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

## Phase 2-3 (next stack item)
- [x] LLM watcher wake in an isolated persistent session once the session binding exists,
      presence-aware countdown, auto-continue dispatch, multi-watcher veto, NDJSON parity
      (`WATCHERS-PLAN.md`).

## Gates
- [x] fmt, workspace tests, UI tests/check/build, culture, VERIFY, ledger, PR.
