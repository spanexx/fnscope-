# IMPL — persistent fnscope service

Status: Implemented (Wave 2, 2027-01-02) with the delivery notes below.

## Phase 1 — Runtime extraction and foreground daemon

1. Create `crates/fnscope-daemon` (binary + library) depending on
   `fnscope-server`, `fnscope-store`, watcher modules.
2. Extract startup wiring from `crates/fnscope-cli/src/main.rs` /
   `apps/desktop/src-tauri/src/main.rs` into `DaemonRuntime::start(config)`:
   store open/migrate, `WorkspaceServer` start, graceful shutdown hook.
3. Add `fnscope daemon run --foreground`; discovery file + health fields;
   singleton lock; light status route.
4. Keep current in-process modes behind flags; tests prove foreground daemon
   serves the same API and CLI forward behavior.
5. Add crash-safe shutdown/recovery skeleton (dangling turns already handled).

## Phase 2 — Watcher coordination integrated

1. Implement `docs/features/watcher-coordination` pack (board, coordinator,
   presence heartbeats, TTL/expiry).
2. Daemon startup runs `expire_stale`; coordinator tick owns countdowns and
   project execution lease.
3. End-to-end test: flow/planning watchers on same patch emit one prompt;
   restart during countdown expires without replay.

## Phase 3 — Client mode and auth

1. Shared `DaemonDiscovery` (port, pid, token path, version) with user-only
   permissions; Origin/Host guard remains.
2. `DaemonClient` in CLI/desktop: ensure/attach, health/version handshake,
   auth header, SSE reconnect; `fnscope open` attaches/reuses daemon.
3. Desktop: connect webview to daemon URL when healthy; embedded server only
   when explicitly requested (`--embedded`) or no daemon support.
4. Browser bootstrap token flow + tests rejecting unauthenticated mutation.

## Phase 4 — Autostart/service packaging

1. `ServiceInstaller` trait + Windows Task Scheduler adapter, Linux systemd
   user unit (with fallback), macOS LaunchAgent plist.
2. CLI `fnscope service install|uninstall|start|stop|restart|status|logs|doctor`.
3. Installers (`scripts/build-install-fnscope.sh`, desktop bundles) install
   daemon binary and register/refresh autostart; four-surface check includes
   daemon health.
4. Logging rotation + status diagnostics.

## Phase 5 — Hardening and rollout

1. Fault tests: double start, port conflict, kill -9 during turn/countdown,
   DB migration failure, sidecar crash loop, token mismatch, SSE reconnect.
2. Security review against localhost attack surface; redact logs.
3. Docs: operator guide, troubleshooting, uninstall, headless system service
   notes.
4. Full local verify, all surfaces, release notes and version bump.

## Delivery notes (Wave 2)

- Phase 1: `crates/fnscope-daemon` (`config`, `discovery`, `lock`, `runtime`,
  `client`, `supervisor`), `fnscope-daemon` binary, `fnscope daemon run`,
  discovery/health/status, singleton lock and recovery skeleton landed.
- Phase 2: existing `watcher-coordination` store/claim expiry and server startup
  notices remain the recovery path; daemon startup runs `interrupt_dangling_turns`
  and `WorkspaceServer` startup expires claims without replaying prompts. A
  daemon-owned coordinator tick beyond the existing watcher presence timers is
  still future work.
- Phase 3: `DaemonClient` attach/ensure, token middleware, browser cookie
  bootstrap, CLI forwarding headers, `fnscope open` attach and desktop
  `?bridge=sse` attach landed.
- Phase 4: `ServiceInstaller` trait with Linux systemd-user/XDG, Windows Task
  Scheduler and macOS LaunchAgent adapters; `fnscope service ...` lifecycle,
  status/logs/doctor and 2 MB log rotation landed. Installers still ship the
  main CLI/desktop surfaces; the standalone daemon binary is optional at runtime.
- Phase 5: lifecycle/auth/CLI smoke tests and local verification gates are
  recorded in `VERIFY-persistent-service.md`; live OS login autostart and kill-9
  sidecar orphan checks remain platform-specific follow-ups.

## Non-goals

- No cloud/remote multi-user server in first release.
- No Windows Session 0 service as default.
- No kernel/Rust rewrite of the workspace server; reuse existing routes/state.
- No automatic replay of stale watcher prompts after restart.
