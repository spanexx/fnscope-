# 0009 - A stop and a project delete cancel the server-side turn

Status: accepted 2026-12-13.

## Context

`POST /api/scopes/{id}/assistant` runs the whole agent loop inside the request with
`spawn_blocking`. Aborting the browser fetch, closing the tab or deleting the project does not
stop that loop: it keeps stepping, calling tools and writing. Because the loop's own
`workspace.scanProject` / `workspace.generateCode` call `Store::upsert_graph`, a deleted project
can be re-registered and keep drawing schemas and functions. The UI can only hide this, and with
`scope === null` the Live Operator pill and the dock merely grey out.

## Decisions

- **Cancellation is cooperative and per turn.** `CancelToken` is an `Arc<AtomicBool>` in the agent
  controller config, checked at every step boundary and before every tool call. A cancelled turn
  seals with the existing `SealingReason::Interrupted` and keeps its partial transcript.
- **The server owns the registry.** `AgentRuns` maps `root + execution scope` to a token, so a
  stop or a delete can reach every live turn for a project without a global flag that would cancel
  a second project.
- **The UI cancels through the API.** `stop()`, a project switch with a live ask, and Clear
  Working Focus post `POST /api/scopes/{id}/assistant/cancel` before aborting the fetch.
- **Delete, cancel, wait, forget.** `DELETE /api/scopes/{id}` cancels first and waits up to five
  seconds for the loop to retire its entry before `Store::forget`. `ScanTool` and `GenerateTool`
  also check the token before writing, so a tool that started just before the cancel cannot
  resurrect the project.
- **No rollback.** Writes already made stay; the sealed, interrupted scope shows what happened.
- **An empty state names the problem.** With no project open, the Live Operator card and composer
  say a project is required instead of looking broken.

## Why

A turn that keeps working after the user stopped it is a correctness and trust failure, not a
cosmetic one: it writes files and blueprint rows the user believes they ended. Cancellation has to
live where the loop can observe it, and deletion has to be ordered after it.

## Consequences

- An in-flight model or tool call still finishes; the stop is observed at the next boundary. That
  is stated in the UI copy and the docs rather than pretending to kill a provider request.
- The registry is in-process; a server restart has nothing left to cancel.
- A delete can wait up to five seconds when a long tool is running; after that it deletes anyway.
- `SealingReason::Interrupted` and the store's `interrupted` seal reason finally have a producer.
