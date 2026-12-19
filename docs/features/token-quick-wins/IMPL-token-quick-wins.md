# IMPL — token quick wins

Pack: `token-quick-wins`
Route: feature-pipeline
Worktree: `feature/token-quick-wins` (stacked on `feature/watcher-orchestration`)
Contract: `docs/contract/rust-api.md` §54

## Phase 1a — Goal payloads, spill and cleanup [goal/spill slice + orchestrator wiring]
- [x] Spill preview constants 4,000/1,000 and the created-scope registry.
- [x] `goal.get` bounded outline payload with INCOMPLETE warning and paging recipe
      (paging uses line offsets because `workspace.read_file` pages by line).
- [x] `plan.upsert` compact echo.
- [x] Shutdown drain and project-delete spill cleanup (`workspace::remove_project_spill`
      wired from the delete route; startup keeps the 24 h stale sweep).
- [x] Tests: outline, warning, paging, small goal inline, spill cleanup.

## Phase 1b — Blueprint echoes and id hints [blueprint slice]
- [x] Compact `upsertSchema`, `upsertDraft`, `wireEdge` payloads.
- [x] Name-vs-id pre-check with the matching `sch_...` suggestion (D-63 recorded).
- [x] Tests for the compact shapes and the hinted error.

## Phase 1c — Tool-name resolver [naming slice + orchestrator wiring]
- [x] `fnscope-agent/src/tool_names.rs` `resolve_tool_name` with rules and tests.
- [x] `tools.discover` lookup uses it in the live `DiscoverHandler` and `discover_schemas`.
- [x] MCP dispatch normalizes the incoming name (`mcp::resolve_registry_tool_name`).
- [x] OpenCode label helpers keep their behavior: the sidecar event context has no
      registry to resolve against (documented in code).
- [x] Regression tests for `blueprint.upsertSchema`, `fnscope_blueprint_upsertSchema`,
      `fnscope_upsertDraft`; tools/list still canonical.

## Phase 1d — Token headline [orchestrator]
- [x] `replyMeta.ts` split headline + tooltip.
- [x] `test-lib.mjs` cases cached > 0, cached = 0, reasoning > 0.
- [x] `simulate.mjs` scenarios (new pack sim; the assistant-reply-meta sim updated).

## Gates
- [ ] fmt, workspace tests, UI tests/check/build, culture, VERIFY, ledger, PR.
