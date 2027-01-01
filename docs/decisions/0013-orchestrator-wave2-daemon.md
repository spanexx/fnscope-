# 0013 - Wave 2 orchestrator foundation: persistent daemon, token auth, client attach and service installers

Status: accepted 2027-01-02.

## Context

Wave 1 added the durable clock/receipt ledger, target-session metadata and engine
guidance/image parity, but the workspace server still lived inside the CLI
terminal or the Tauri process. Persistent-service docs were `Status: Planned` and
the daemon crate, discovery file, authentication token, service CLI and client
attach path did not exist.

## Decisions

- **New `crates/fnscope-daemon` crate.** `DaemonConfig` derives per-store paths
  (`daemon.json`, `daemon.token`, `daemon.lock`, `daemon.log`) beside the
  configured store; `fnscope-daemon` is a standalone foreground binary and the
  library composes the existing `WorkspaceServer`/`Store`.
- **Singleton ownership.** A create-new lock file records the live pid, replaces a
  stale lock for a dead process, and a healthy compatible discovery record is
  reused instead of starting a second listener. Recovery calls
  `Store::interrupt_dangling_turns` before serving; existing server startup still
  expires watcher claims and parks suspended turns without auto-resume.
- **Per-install bearer token.** The daemon generates a persistent 256-bit token
  written user-only (0600 on Unix), publishes its path in `daemon.json`, and
  installs it into `AppState` through `WorkspaceServer::set_daemon_token`
  without changing `WorkspaceConfig` or existing JSON callers. When a token is
  set, every `/api/*` route except `/api/health` requires `Authorization: Bearer`,
  `X-Fnscope-Token`, `fnscope_token` cookie, or `?token=`; a matching token on
  `GET /` sets a strict HttpOnly SameSite=Strict bootstrap cookie. The existing
  Host/Origin/site guard still runs first. Embedded servers remain tokenless.
- **Daemon status and health.** `/api/health` adds `pid`, `schema` and `uptimeMs`;
  authenticated `GET /api/daemon/status` reports pid, version, schema, uptime,
  bind, auth mode, active turn count, active watcher-claim count and OpenCode
  readiness. `Store::count_active_watcher_claims` is additive.
- **Client attach.** `DaemonClient::attach` validates version, schema, UI hash,
  pid and authenticated status before trusting discovery and removes stale
  records. `ensure` launches the resolved daemon process detached (preferring
  `FNSCOPE_DAEMON_BIN` or a sibling `fnscope-daemon`, otherwise the current
  `fnscope` binary with `daemon run`) and waits boundedly for health. CLI
  forwarding adds the matching bearer token from discovery; `fnscope open`
  attaches/reuses the daemon by default, refreshes scopes, opens the tokenized
  URL, and keeps the old single-process lane behind `--foreground` or
  `FNSCOPE_EMBEDDED`.
- **Desktop attach.** The desktop webview attaches to a healthy daemon when one
  is discoverable and appends `bridge=sse`; `ui/src/platform/uiBridge.ts` honors
  that query flag so frontend-tool acknowledgements use HTTP against the daemon
  instead of Tauri IPC. `--embedded` or `FNSCOPE_EMBEDDED` keeps the embedded
  server and native IPC bridge.
- **Service façade and adapters.** `fnscope service install|uninstall|start|stop|
  restart|status|logs|doctor` drives a `ServiceInstaller` trait with Linux/WSL
  user-systemd or XDG autostart fallback, Windows Task Scheduler ONLOGON, and
  macOS LaunchAgent adapters. Stop sends SIGTERM on Unix or tree-kills on Windows
  and removes stale discovery/lock files. Logs rotate at 2 MB.
- **Bounded child supervision.** `DaemonSupervisor` tracks child trees and
  exposes bounded exponential backoff (five attempts, capped 8 s); graceful
  shutdown stops the server (which terminates OpenCode sidecars), removes
  discovery and releases the lock.

## Why

A daemon must outlive browser tabs, CLI terminals and the Tauri window without
weakening the loopback security model or duplicating route logic. Keeping the
token outside `WorkspaceConfig` avoids widening the locked JSON/workspace
contract, while persisted discovery and token files let every surface attach to
the same instance. Platform adapters stay behind one trait so the CLI façade is
the only lifecycle surface.

## Consequences

- Default `fnscope open` now starts or reuses a background daemon; `--foreground`
  remains the deterministic embedded lane for tests and debugging.
- Daemon clients must present the token; browser/Tauri attach seeds an HttpOnly
  cookie through the tokenized URL, and CLI forwarding reads the token from
  discovery.
- The daemon crate is mapped to `docs/features/persistent-service/` in
  `scripts/check-culture.sh`; `daemon_lifecycle` integration tests cover
  singleton reuse, stale discovery replacement, token rejection/cookie bootstrap
  and cleanup.
- Windows Task Scheduler and macOS LaunchAgent adapters are compile-tested and
  unit-tested for command/template generation; live login autostart checks remain
  platform-specific surface checks.
