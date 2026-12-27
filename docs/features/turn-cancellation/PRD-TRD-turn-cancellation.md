# PRD-TRD - stop a live turn and stop deleted-project runs

## Problem

`POST /api/scopes/{id}/assistant` runs the whole agent loop inside the request
(`spawn_blocking`). The browser can abort its fetch, but the server loop keeps stepping, calling
tools and writing. `DELETE /api/scopes/{id}` only calls `Store::forget`; a live turn then keeps
writing, and its own `workspace.scanProject` / `workspace.generateCode` rescans call
`Store::upsert_graph`, which re-creates the deleted project row. The work continues with no
visible owner: schemas and functions appear again, and the reopened project subscribes to the
same root-derived scope id, so the old events look like the new project's work.

The UI can only hide this: `requestRef.abort()` frees the composer, and `LiveOperator` /
the assistant dock disable when `scope` is null, with no explanation.

## Required behavior

### 1. A stop is a server-side cancel

- `POST /api/scopes/{id}/assistant/cancel` cancels every live turn whose project root matches
  that scope. Response: `200 {"ok":true,"cancelled":N}`; `N` is the number of live turns.
- The controller checks the turn's `CancelToken` at the top of every step and before every tool
  call. On a cancelled token it seals with `SealingReason::Interrupted`, returns the partial
  transcript and any assistant prose already produced, and does not execute another tool or emit a
  late `FinalReply`.
- The archived assistant message status becomes `interrupted` and keeps that partial answer text
  so the stopped turn remains visible in the transcript; the scope row seals with reason
  `interrupted` (already allowed by the store schema). When Stop happens before any prose arrives,
  a non-empty persisted scope trace (thoughts/tools) keeps the interrupted assistant row hydrated;
  truly empty interrupted rows stay hidden.
- A model call or tool already executing is not interrupted mid-call; cancellation is observed at
  the next boundary. Nothing new starts after that.
- The UI `stop()` posts the cancel before aborting the fetch. Project switches and Clear Working
  Focus use the same path, so navigating away cannot leave a turn running.

### 2. Delete cancels before forgetting

- `DELETE /api/scopes/{id}` cancels every live turn for that root, then waits up to 5 seconds for
  the registry to report no live turn for the root, then calls `Store::forget`.
- If the wait times out, the delete still proceeds; the cancelled loop cannot start a new tool.
- A late write from an in-flight tool fails against the missing project instead of re-creating it.
  `workspace.scanProject` and `workspace.generateCode` check the token before their write.

### 3. Live-turn registry

- Server state owns a `AgentRuns` registry: key = canonical project root + execution scope id,
  value = root and `CancelToken`.
- `begin(root, scope_id) -> CancelToken` registers; `end(key, token)` removes only its own token;
  `cancel_root(root) -> usize` cancels every entry for the root; `active_for_root(root) -> usize`
  reports live entries.
- The registry is in-process, like the terminal registry; a server restart leaves nothing running.

### 4. Explicit empty state

- With no project open, the canvas states `No project open` and the assistant dock states that a
  project is required, instead of a silently greyed surface.
- Live Operator stays disabled (no scope) with its existing title; the empty state explains why.

## API surface

- New: `POST /api/scopes/{id}/assistant/cancel` → `200 {"ok":true,"cancelled":N}`,
  `404 {"error":"unknown scope: ..."}` for an invalid or unknown id.
- Changed behavior, same shape: `DELETE /api/scopes/{id}` now cancels and waits before
  `Store::forget`; it still returns `{"ok":true,"removed":"<id>"}`.
- No store schema, archive, SSE or event-vocabulary change.

## Acceptance

1. Starting a turn, then posting cancel, stops the loop before the next tool call; the scope seals
   as `interrupted` and the message status is `interrupted`.
2. Deleting a project mid-turn cancels it; after the delete the project row is gone and a
   subsequent scan does not reappear on its own.
3. A second project's turn is not cancelled by the first project's cancel or delete.
4. `scoped_assistant` without the agent loop and every read route are untouched.
5. The UI posts cancel on Stop, on project switch with a live ask, and on Clear Working Focus.
6. No project open shows the explicit empty state; Live Operator and the composer are disabled
   and the missing-project reason is visible.

## Tests

- `fnscope-agent`: cancel before the first step → `Interrupted`, no model call; cancel during the
  first model reply → no tool call executed, `Interrupted`, `ScopeSealed{reason:"interrupted"}`.
- `fnscope-server`: registry unit tests (begin/end/cancel_root/isolation between roots); a route
  test that cancel returns the live count; a delete test that a live turn is cancelled before
  `forget` (fake harness with a token-aware tool).
- `ui`: `cancelAssistantTurn` URL/method test; empty-state render test.
