# VERIFY — persistent fnscope service

Status: Planned verification matrix.

## Lifecycle

- [ ] Foreground daemon starts, writes discovery, serves health/UI, stops
      cleanly, removes discovery and releases lock.
- [ ] Second daemon start reuses healthy daemon or exits with readable message.
- [ ] Stale discovery (dead pid/wrong port/version) is replaced atomically.
- [ ] Daemon starts at login on Windows, WSL/Linux (systemd user where
      available), macOS; `fnscope service status` reports healthy.
- [ ] `fnscope service stop` stops the daemon; `uninstall` removes autostart.

## Continuity

- [ ] Start an assistant turn, kill UI/window/terminal: turn finishes in daemon;
      reopening UI reattaches to transcript and live scope.
- [ ] Watcher countdown runs while UI closed; prompt dispatches once if fresh.
- [ ] Kill -9 daemon mid-turn/countdown; restart expires stale claims/turns and
      shows recovery notices without replaying stale prompts.
- [ ] SSE reconnect after daemon restart/network blip resumes/hydrates without
      losing events or duplicating user turns.

## Security

- [ ] Loopback only by default; non-loopback bind requires explicit flag.
- [ ] Mutating routes and SSE reject missing/wrong token; token file is
      user-readable only; logs never contain API keys/token.
- [ ] Origin/Host guard rejects foreign origins.
- [ ] Existing workspace containment/permission checks still pass.

## Operations

- [ ] Health reports pid/version/uptime/schema/active turns/watcher claims/
      sidecars; logs rotate and redact secrets.
- [ ] Sidecar crash restarts with bounded backoff; shutdown removes children
      and temp dirs.
- [ ] Upgrade migrates DB transactionally; failed migration refuses startup and
      preserves backup.

## Gates and surfaces

- Targeted crate tests + fault-injection tests + browser attach test.
- `bash scripts/verify-local.sh` before push.
- Install and check all four surfaces: browser bundle, WSL CLI, Windows CLI,
  Tauri desktop; `bash scripts/check-surfaces.sh`.
