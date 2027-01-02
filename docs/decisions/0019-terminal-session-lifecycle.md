# 0019 - Terminal session lifecycle, explicit close and process cleanup

Status: accepted 2027-01-02.

## Context

The shared PTY registry capped at 32 sessions but never removed exited sessions
outside the UI DELETE route, had no agent close tool, never killed terminal
children on server shutdown or project removal, and the terminal dock merged
server polls as a growing union. A 32-command transcript hit
`too many terminal sessions (limit 32); close one first` with no agent recovery
path (issue #182).

## Decisions

- **Owner-aware exit TTL.** `LifecyclePolicy` defaults to a 5 s agent exit TTL,
  300 s user exit TTL and 200 ms background sweep. One-off agent command sessions
  created by `terminal.run` override the post-exit grace to 1.2 s after their
  result is delivered. Live shells are never TTL-reaped.
- **Oldest-exited eviction.** At the 32-session cap, `SessionRegistry::create`
  evicts the exited session with the earliest start time, kills it outside the
  lock, then spawns; if all slots are live the existing error remains.
- **Explicit `terminal.close`.** A server-owned tool `{ sessionId }` returns
  `{ ok, sessionId, closed, owner, status }`, kills/removes the session and is
  catalogued, ask-gated in build/limited/OpenCode policy, denied in plan/read-only,
  mentioned in guidance and auto-included in the Code Mode manifest.
- **Process-tree ownership.** Unix kills the PTY process group and waits briefly;
  Windows runs `taskkill /PID <pid> /T /F` before killing/waiting the child.
  `WorkspaceServer::shutdown` calls `shutdown_all`, registry `Drop` is a fallback,
  and successful `DELETE /api/scopes/{id}` calls `remove_for_project`.
- **Authoritative UI reconcile.** `mergeTerminalSessions` drops tabs absent from
  the latest server list while preserving order and server status rows, so reaped
  or evicted sessions cannot leave stale tabs.

## Consequences

- Completed agent command tabs retire after ~1.2 s; callers keep the returned
  output/tail/digest and can still close or inspect during the grace.
- A second pass of cleanup remains for idle live user shells only if a future
  requirement asks to expire open shells; today open shells stay bounded by the
  32-slot cap and explicit close.
- No HTTP route or `SessionView` field changed; additive `terminal.close` tool
  and additive Rust lifecycle methods are recorded in contract section 76.
