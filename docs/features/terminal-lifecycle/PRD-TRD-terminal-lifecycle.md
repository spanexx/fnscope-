# PRD-TRD — terminal session lifecycle and cleanup

## Goal

Keep the shared PTY registry bounded and recoverable: exited sessions retire
automatically, the 32-session cap evicts dead sessions instead of hard-failing,
the agent can close a session explicitly, and server shutdown or project removal
kills owned process trees. The terminal dock mirrors server cleanup instead of
keeping stale tabs.

## Behaviour

- `LifecyclePolicy` defaults: `agent_exited_ttl = 5 s`,
  `user_exited_ttl = 300 s`, `sweep_interval = 200 ms`. `SessionRegistry::new()`
  uses defaults; `SessionRegistry::with_policy(policy)` accepts custom timing.
- Exited sessions are reaped by a background sweeper and lazily on
  `list`/`get`/`create`. Live shells remain open; no active session is TTL-reaped.
- One-off agent command sessions created by `terminal.run` set a 1.2 s
  per-session post-exit grace so their result is delivered before the tab/buffer
  disappears. `terminal.run` still returns `shellId`/`sessionId` and the full
  output snapshot.
- At `MAX_SESSIONS` (32), `create` evicts the exited session with the earliest
  start time (killing it outside the lock) and then spawns the new session. If
  all 32 sessions are live it still fails with
  `too many terminal sessions (limit 32); close one first`.
- `terminal.close` is a server-owned tool with schema `{ sessionId: string }`;
  success returns `{ ok: true, sessionId, closed: true, owner, status }`. It
  kills and removes one session, including its process tree. Missing/unknown ids
  return failed observations.
- `SessionRegistry::remove_for_project(scope_id, root)` kills and removes every
  session whose `scopeId` matches or whose canonical cwd is the project root or a
  descendant. `DELETE /api/scopes/{id}` calls it after a successful forget.
- `SessionRegistry::shutdown_all()` kills every session and clears the registry;
  `WorkspaceServer::shutdown` calls it and `Drop for SessionRegistry` is a final
  fallback. Unix kills the PTY process group and waits briefly for it to clear;
  Windows runs `taskkill /PID <pid> /T /F` before killing and waiting the child.
- Permissions/catalog/guidance: `terminal.close` is in the catalog (all build
  modes), mutating in the shared classifier, ask in build/limited policy, denied
  in plan/read-only, locked in the watcher mutating list, mentioned in shared
  shell guidance, and automatically present in the Code Mode signature index as
  `fnscope.terminal.close({sessionId:str}) [mut]`. OpenCode permission config
  derives an ask rule for `fnscope_terminal_close`.
- UI `mergeTerminalSessions` reconciles against the authoritative server list:
  server rows win, new rows are appended, and tabs missing from the server
  snapshot are removed. The dock's 1.5 s poll uses this reconcile; the selected
  live session is unchanged while present.

## Non-goals

- No new HTTP route, no change to `SessionView` wire fields, no remote terminal.
- No persistence across server restart and no desktop Cards runner change.
- No TTL reaping of live user shells (they are bounded by the 32-slot cap and
  explicit close).

## Acceptance

1. More than 32 sequential `terminal.run` commands succeed; exits are evicted in
   oldest-started order; all-live cap still refuses.
2. A finished one-off agent command session leaves the registry after its short
   grace; expired exited sessions are reaped in the background.
3. `terminal.close` spec, execution, permission policy, catalog, guidance, Code
   Mode index and manifest tests pass.
4. Shutdown and project removal kill owned sessions/process trees and clear the
   registry entries (Unix child process check included).
5. UI tests cover merge/removal of reaped tabs; browser lane checks the dock
   does not accumulate stale tabs after reaped agent sessions.
6. `cargo fmt --all -- --check`, workspace tests, UI tests, modularity and culture
   gates pass (orchestrator run).
