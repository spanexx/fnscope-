# VERIFY — session tree, read-only sub-agent visibility and orchestrator mode

Pack: `session-tree-watchers`
Date: 2026-12-19
Worktree branch: `feature/session-tree-watchers` (stacked on `feature/live-sync-change-tracking`)
GRILL: `docs/features/session-tree-watchers/GRILL-session-tree-watchers.txt`
PRD-TRD: `docs/features/session-tree-watchers/PRD-TRD-session-tree-watchers.md`
Contract: `docs/contract/rust-api.md` §52

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (`TESTS_EXIT:0`; server 335, parser 185, store 86, CLI 67, agent 59, core 50, model 31, enrich 12, doc 7) |
| `npm --prefix ui test` | pass (184 tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (177 source files)` |
| `bash ui/build.sh` | pass |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Store evidence (schema 26)

The store tests cover `agent_sessions`: a full round-trip of every field, owner-key
registration updating the existing row instead of duplicating it, main-first listing,
partial updates that keep unnamed fields, an error for an unknown id, project cleanup,
and empty ids generating distinct `fs_<hex>` values.

## Server evidence

`session_routes_list_the_tree_and_reject_read_only_prompts` registers a read-only
subagent row and proves:
- `GET /api/scopes/{id}/sessions` returns it with `interactionMode: "read_only"`;
- `POST /api/scopes/{id}/assistant` with `targetSessionId` pointing at it returns
  HTTP 403 before any model call (server-enforced read-only).

`native_guidance_includes_shared_rules_and_mode` proves the orchestrator paragraph
is capability-gated: the default text says there is no sub-agent spawning, and
`native_guidance_with("build", true)` contains the orchestrator path instead.
The OpenCode prompt uses the subagent-capable variant and the engine descriptor
reports `subagents: true` for OpenCode, false for built-in and external adapters.

## OpenCode child sessions

The adapter registers a `task` child from `state.metadata.sessionId`, routes its
message/part frames through a separate emitter into `s<parent>.<k>`, excludes those
message ids from the parent's final answer, and aborts every child on cancel. The
code path is covered by compilation and the existing OpenCode translator tests; a
live child-session run is not exercised in this PR.

## Deviations (documented in GRILL/contract)

- Actor identity is carried by the child scope and its `agent_sessions` row, not by
  new `StreamEvent` fields, so the following watcher work can extend the envelope
  deliberately.
- The inline sub-agent card under the spawn row is not added; the Sessions list in
  the drawer is the entry point into the read-only viewer.
- Catch-up enumeration on SSE connect is not added; child discovery comes from the
  task tool metadata and child frames share the sidecar stream.
- Watchers, timers and multi-watcher orchestration (Phases 4-6) are the next stack
  item on this branch: `docs/features/session-tree-watchers/WATCHERS-PLAN.md`.

## Surface delivery

Pending the Desktop workflow for the stack top; the browser and WSL CLI surfaces
will be verified together with the two PRs below this one.
