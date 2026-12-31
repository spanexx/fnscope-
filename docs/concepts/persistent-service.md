# Persistent fnscope service (underground runtime)

## Current shape and why it fails underground

- `fnscope open` runs the workspace server inside the invoking terminal
  process; stopping the terminal kills turns, watchers and sidecars.
- The desktop app starts an in-process Tokio runtime and `WorkspaceServer` tied
  to the Tauri process/window lifetime.
- Watcher countdowns and presence are in-memory (`WatcherPresence`), and
  OpenCode sidecars/child processes are owned by the server process.
- A second CLI write path can forward to a healthy active server via
  `active_server.rs`, which proves the client/worker split is feasible.

For watchers, assistant turns and retries to keep working when the UI closes,
fnscope needs one long-lived owner of runtime state.

## Target architecture

```
┌──────────────────────────── fnscope-daemon (per-user, background) ───────────┐
│ DaemonRuntime                                                                │
│  ├─ singleton lock + discovery (daemon.json, token file)                     │
│  ├─ WorkspaceServer (existing Axum routes + embedded UI)                     │
│  ├─ Store (SQLite: projects, turns, events, watcher claims, settings)        │
│  ├─ Turn scheduler + conversation leases                                     │
│  ├─ WatcherCoordinator + WatcherBoard (claim/TTL/fencing)                    │
│  └─ DaemonSupervisor (provider workers, OpenCode sidecars, cleanup)          │
└───────────────▲──────────────────────────────▲───────────────────────────────┘
                │ loopback HTTP/SSE + token   │
      ┌─────────┴────────┐          ┌──────────┴─────────┐
      │ CLI DaemonClient │          │ Desktop/Tauri      │
      │ fnscope service  │          │ webview -> daemon  │
      └──────────────────┘          └────────────────────┘
                       browser tabs (same daemon URL)
```

The daemon composes existing server components; it does not reimplement the
workspace, tools or UI. UI, desktop and CLI become clients.

## Black-box modules

### `DaemonRuntime` (library) + `fnscope-daemon` (binary)

- Starts/stops store, listener, coordinator, supervisor, recovery sweep.
- Owns signals and graceful shutdown; exposes readiness only after recovery and
  bind succeed.
- Errors are explicit: lock held by healthy daemon (attach/exit 0), stale lock
  (recover), bind conflict, migration failure, incompatible schema.

### `DaemonDiscovery`

- Atomic JSON file in the user app-data directory:
  `{ port, pid, version, startedAt, schema, tokenFile }`.
- Token stored separately with user-only permissions (0600/ACL).
- Readers validate `pid` + health handshake + version before using; stale file
  removed/replaced safely.

### `DaemonSupervisor`

- Tracks child processes and long-lived workers: pid, start time, engine,
  project, health, restart count.
- Bounded exponential restart with jitter; gives up into a visible failed
  state rather than infinite fork loop.
- Startup reaps recorded orphans whose start time matches; shutdown terminates
  process groups and waits bounded.

### `DaemonClient`

- Shared client for CLI and desktop: ensure daemon, handshake/version check,
  attach or start, auth header, SSE reconnect/hydration, typed errors.
- `fnscope open` opens the browser at the daemon URL; `--foreground` keeps the
  old single-process lane for tests/debug.
- Desktop uses the daemon URL when healthy; embedded mode remains fallback.

### `ServiceInstaller` (platform adapters)

- Windows: per-user Task Scheduler entry at logon (hidden, no admin). Optional
  Windows Service mode is a separate headless/admin path because Session 0
  cannot safely open browser/Tauri UI or use interactive shells.
- Linux/WSL: systemd user unit where systemd is available; fallback XDG
  autostart / explicit `fnscope service start` (WSL often lacks systemd).
- macOS: LaunchAgent plist in `~/Library/LaunchAgents`.
- One CLI facade: `fnscope service install|uninstall|start|stop|restart|status|logs|doctor`.

## Lifecycle

1. **Start:** acquire singleton lock; load config; open/migrate store; recover
   turns/claims/children; bind loopback; write discovery; serve.
2. **Work:** turns and watcher countdowns are durable/board-driven; UI
   disconnects do not cancel them. Provider retries run in supervisor/worker
   context with cancellation.
3. **Attach:** clients discover daemon, verify health/version, authenticate, and
   load/hydrate session state; SSE resumes by sequence.
4. **Stop/restart:** stop accepting; mark in-flight work with explicit status;
   cancel countdowns with notices; terminate children; flush; release lock.
   Restart expiry guarantees no stale watcher prompt replay.
5. **Upgrade:** install new versioned binary, verify health after restart; keep
   rollback path; older binary refuses newer DB schema.

## Security

- Bind `127.0.0.1` by default; remote bind requires explicit opt-in.
- Per-install bearer token for mutations and SSE; strict Host/Origin checks;
  no wildcard CORS.
- Token file user-only; logs redact secrets and tokens.
- Runs as the logged-in user, never admin/system by default.
- Existing workspace containment, permission gates and read-only watcher
  enforcement remain in force.

## Failure model and guardrails

| Failure | Behavior |
| --- | --- |
| Second daemon start | Detect healthy instance via lock/discovery, attach/reuse or exit readable. |
| Daemon crash during turn | Durable turn marked interrupted on next start; transcript/events preserved; user can resume. |
| Crash during watcher countdown/claim | Claim expires; visible stop notice; no automatic replay. |
| Orphan sidecar after crash | Startup supervisor kills recorded PID/group after start-time verification. |
| Unauthorized localhost client | 401/403 on mutations/SSE; loopback alone is not authentication. |
| Port conflict | Retry bounded, then fail with diagnostics; never silently bind another interface. |
| DB migration failure | Refuse startup; keep backup; log actionable error. |
| Sidecar crash loop | Bounded backoff and visible failed health; no fork bomb. |

## Rollout phases

1. Extract `DaemonRuntime`, add foreground daemon + discovery/health.
2. Land watcher coordination (claims/TTL/revalidation) inside daemon runtime.
3. Convert CLI/desktop/browser to `DaemonClient` with auth and reconnect.
4. Add platform autostart + `fnscope service` CLI + installer wiring.
5. Fault/security hardening, docs, four-surface verification.

Detailed decisions and acceptance criteria live in
`docs/features/persistent-service/` and
`docs/features/watcher-coordination/`.
