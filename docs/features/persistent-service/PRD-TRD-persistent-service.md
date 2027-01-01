# PRD-TRD — persistent fnscope service (underground runtime)

Status: Implemented (Wave 2; architecture locked in GRILL). Platform login autostart live checks remain platform-specific. See "Wave 2 delivery" below and contract §69.

## Problem

fnscope's runtime dies with its surface:

- CLI `fnscope open` owns the server inside the terminal process; Ctrl+C or
  closing the shell kills listeners, turns, watchers and countdowns.
- Desktop starts an in-process Tokio runtime/server in the Tauri process; closing
  the window ends assistant turns and watchers.
- Watcher presence/countdowns are in memory (`WatcherPresence`).
- Sidecars (OpenCode) and child processes are owned by the server process.

## Goal

A per-user background daemon (`fnscope-daemon`) owns the store, workspace
server, turn scheduler, watcher coordinator, provider streams and child
sidecars. CLI, desktop, browser tabs and watchers connect to it as clients.
Closing the UI never kills work; restarting the UI reattaches. The daemon is
silent/headless and starts automatically at login.

## Black-box modules

### `fnscope-daemon` binary / `DaemonRuntime` library

- Responsibility: process lifecycle, singleton lock, discovery, auth, autostart
  integration, health, supervised children, graceful shutdown.
- Does not contain tool implementations or UI logic; composes existing
  `WorkspaceServer`, `Store`, watcher coordinator and engine managers.
- Inputs: config (db path, bind address/port, log dir, token path), OS signals.
- Outputs: discovery file (`daemon.json`), status endpoint, exit codes.
- Errors: port/DB lock conflict => readable exit + discovery of healthy
  existing daemon (start second invocation as client or no-op).

### `DaemonSupervisor` (in daemon crate)

- Owns child processes (OpenCode sidecars, optional terminal helpers) with
  PID files/process groups, heartbeat, health checks, bounded exponential
  restart, orphan cleanup on startup/shutdown.
- Owns background tasks (watcher coordinator ticks, recovery sweeps) using
  `CancellationToken`; on shutdown drains or cancels with explicit statuses.

### `DaemonClient` (CLI/desktop/UI transport)

- Reads discovery + token, performs health/version handshake, sends requests
  with auth header, reconnects SSE with `Last-Event-ID`/sequence resume.
- CLI `fnscope open` becomes: ensure daemon → open URL in browser (or attach
  Tauri window to daemon URL). `--foreground` keeps current single-process
  behavior for tests/debug.

### `ServiceInstaller` (platform adapter trait)

- `install`, `uninstall`, `start`, `stop`, `restart`, `status`, `logs`.
- Windows: per-user Task Scheduler at logon (hidden) is the default; optional
  Windows Service mode documented as separate/admin path.
- Linux/WSL: user systemd unit when systemd is available; fallback XDG autostart
  or documented `fnscope service start`.
- macOS: LaunchAgent plist under `~/Library/LaunchAgents`.
- All adapters write the same capabilities/manifest; `fnscope service doctor`
  verifies binary path, autostart entry, discovery, health and token.

### `DaemonConfig` / `Discovery` (shared crate)

- Paths under OS app-data dir: `store.db`, `daemon.json` (port, pid, version,
  startedAt, token hash? token only in separate 0600/ACL file), `logs/`.
- Atomic file writes (temp + rename), restrictive permissions, stale discovery
  cleanup after PID check.

## Runtime model

1. **Single instance:** named mutex / lockfile acquired before bind. If another
   healthy daemon owns the port/discovery, print/return endpoint and exit 0.
2. **Bind:** loopback only by default; `--host` explicit opt-in. Health route
   unauthenticated (minimal info); all mutations/SSE require bearer token or
   same-origin session granted via token exchange.
3. **Recovery on startup:** run migrations transactionally; mark dangling
   queued/running turns `interrupted`; expire expired watcher claims/countdowns
   (never replay stale prompts); prune dead sidecars; rebuild active-turn index.
4. **Scheduling:** durable `turns` queue and conversation leases remain source
   of truth; watcher coordinator shares the same project execution lease; a
   daemon tick drives countdowns and retries.
5. **UI attach:** desktop loads daemon URL instead of starting an in-process
   server when one is available; otherwise can still start embedded server in
   dev/offline mode. Browser tabs keep SSE subscription; reconnection resumes
   from last seq and hydrates persisted events.
6. **Shutdown:** SIGINT/CTRL_BREAK/service stop stops accepting, marks running
   turns interrupted/cancelled with reason, cancels watcher countdowns with
   notices, terminates child sidecars, flushes traces, releases lock.
7. **Upgrade:** new binary starts while old drains? Simplest safe path:
   `service restart` after install; discovery version mismatch forces client
   refresh; DB migrations backward-safe (never start older binary on newer DB
   without backup/refusal). Installer copies versioned binary and switches
   symlink/launcher after health check.
8. **Logs:** rotating file + stderr when foreground; structured fields for
   turns, retries, watcher claims, sidecar restarts; redact API keys/tokens.

## Security

- Loopback bind by default; reject non-loopback Host/Origin as today.
- 256-bit per-install token stored in user-only file; passed via
  `Authorization: Bearer` from CLI/desktop; browser receives token through
  same-origin bootstrap endpoint or URL fragment and keeps it in session
  storage; never log token.
- No unauthenticated filesystem/shell operations; existing workspace containment
  and permission gates stay.
- Autostart runs as the logged-in user, not admin/system.

## API additions

- `GET /api/health` (existing, extended: version, pid, uptime, schema, features)
- `GET /api/daemon/status` (authenticated): active turns, watcher claims,
  sidecars, memory/db paths, last recovery sweep
- `POST /api/daemon/shutdown` (authenticated, optional)
- `GET /api/scopes/{id}/watcher-board` (from watcher-coordination pack)
- CLI `fnscope service ...`, `fnscope daemon run --foreground`

## Loopholes and guardrails

| Loophole | Guardrail |
| --- | --- |
| Two daemons bind/duplicate work | Singleton lock + discovery health check; second invocation reuses healthy instance. |
| Stale discovery points at dead/reused PID | Validate port health + pid/start token/version; rewrite discovery atomically. |
| Unauthenticated localhost attacker (`curl`) | Per-user bearer token for mutations/SSE; strict Origin/Host; token file permissions; no CORS wildcard. |
| Crash leaves running turns/sidecars | Startup reconciliation expires claims, interrupts turns, kills orphans by recorded PID/start time. |
| Stale watcher prompt replays after restart | Countdowns are never persisted; claims expire and wake human (coordinator pack). |
| Restart storm / port race | Bounded backoff, bind retry, single-instance mutex, health-gated readiness. |
| Upgrade corrupts DB | Transactional migrations, backup before migration, older daemon refuses newer schema. |
| Background process leaks logs/battery | Log rotation, idle CPU sleep, bounded polling, status shows resource use. |
| User cannot stop daemon | `fnscope service stop`, UI status action, documented uninstall; never hide process without control. |
| Session 0 service can't open browser | Per-user autostart by default; system service documented as headless only. |

## Acceptance criteria

1. Closing desktop window or CLI terminal while a turn/watcher countdown is
   active leaves the daemon running; re-opening UI reattaches to the same turn
   and transcript.
2. Daemon starts at login on Windows, WSL/Linux (systemd where available), and
   macOS; `fnscope service status` reports healthy with version/uptime.
3. Only one daemon runs per user data directory; second start reuses it.
4. Mutating API without token is rejected; loopback origin checks still pass.
5. Crash/restart test leaves no duplicate watcher prompts, no orphan sidecars,
   and visible recovery notices.
6. Existing CLI/desktop/browser flows keep working via `DaemonClient`; local
   verification and all four surfaces pass.

## Wave 2 delivery (2027-01-02)

- `crates/fnscope-daemon` implements `DaemonConfig`, atomic `DaemonDiscovery`, singleton
  `DaemonLock`, token generation (OS RNG, 0600 on Unix), `DaemonRuntime` composition of
  `WorkspaceServer`/`Store`, recovery (`interrupt_dangling_turns`), discovery publication,
  graceful signal shutdown, `DaemonClient` attach/ensure and `DaemonSupervisor` bounded
  shutdown/backoff.
- Auth middleware lives in `fnscope-server`'s `http_guard`: embedded servers stay tokenless;
  token-enabled daemons require Bearer/`X-Fnscope-Token`/cookie/query token on `/api/*`
  except `/api/health`, and `GET /?token=` seeds an HttpOnly SameSite=Strict cookie.
  `/api/health` adds `pid`, `schema`, `uptimeMs`; authenticated
  `GET /api/daemon/status` reports lifecycle, active turns, watcher claims and OpenCode
  readiness.
- CLI: `fnscope daemon run` and
  `fnscope service install|uninstall|start|stop|restart|status|logs|doctor`; default
  `fnscope open` attaches/reuses the daemon and opens the tokenized URL; `--foreground` or
  `FNSCOPE_EMBEDDED` keeps the embedded server; forwarding commands attach the auth header.
- Desktop: attaches to a discoverable daemon with `?bridge=sse`; `--embedded` keeps the
  in-process server/Tauri IPC bridge.
- Deferred/known limits: live Windows Task Scheduler/macOS LaunchAgent login checks are not
  run inside WSL; the isolated `fnscope-daemon` binary is built/installed alongside the CLI
  but service launch falls back to `fnscope daemon run` when only the four installed surfaces
  exist; orphan sidecar PID reconciliation beyond existing startup temp pruning remains a
  later hardening item.
