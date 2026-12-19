# IMPL — session tree, read-only sub-agent visibility and orchestrator mode

Pack: `session-tree-watchers`
Route: feature-pipeline
Worktree: `feature/session-tree-watchers` (stacked on `feature/live-sync-change-tracking`)
Contract: `docs/contract/rust-api.md` §52

## Phase 1a — Store session tree (schema 26) [delegated: store slice]
- [x] `STORE_SCHEMA_VERSION = 26`; `agent_sessions` table, index and partial unique owner index.
- [x] `AgentSession` type and register/list/get/update methods (register upserts by owner key).
- [x] Tests: round-trip, owner upsert, list order, update fields, unknown id.

## Phase 1b — Server endpoints and guard [server slice]
- [x] `AgentSessionView` and the two session routes.
- [x] `AssistantRequest.targetSessionId` with 403/404 handling.
- [x] Register the main session row when an ask starts (engine, model, event scope `s<seq>`)
      and mark it running/complete.

## Phase 1c — UI read-only viewer [delegated: UI slice]
- [x] `sessionViewer.ts` pure helpers + tests.
- [x] Session list API, selected-session state, sticky header, sibling pills, Back,
      read-only banner, event rendering through the existing scope renderer.

## Phase 2 — OpenCode sub-agent visibility [server slice]
- [x] `EngineCapabilities.subagents` (OpenCode true).
- [x] Register child sessions from `task` tool metadata; forward child frames.
- [x] Cascade abort of children on cancel.
- [x] Inline sub-agent card under the spawn row in the drawer.

## Phase 3 — Orchestrator guidance [server slice]
- [x] Capability-gated direct/orchestrator/fallback instructions in `guidance.rs`.

## Phase 4-6 — Watchers, timers and multi-watcher orchestration
- [ ] Next stack item on the same branch (`docs/features/session-tree-watchers/WATCHERS-PLAN.md`).

## Gates
- [x] `cargo fmt --all -- --check`, `cargo test --workspace`,
      `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`,
      `bash scripts/check-culture.sh`.
- [x] VERIFY + ledger entry, then the stacked PR.
