# VERIFY — persistent fnscope service

Status: Wave 2 verification record (2027-01-02). Architecture/plan: `GRILL-persistent-service.txt`,
`PRD-TRD-persistent-service.md`, `IMPL-persistent-service.md`; additive contract §69 and decision 0013.

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Daemon unit tests | `cargo test -p fnscope-daemon --lib -- --test-threads=1` | 9 passed, 0 failed |
| Daemon lifecycle integration | `cargo test -p fnscope-daemon --test daemon_lifecycle -- --test-threads=1` | 2 passed, 0 failed |
| Server auth middleware tests | `cargo test -p fnscope-server --lib daemon_auth -- --test-threads=1` | 3 passed, 0 failed |
| CLI parser/unit tests | `cargo test -p fnscope --bin fnscope -- --test-threads=1` | 109 passed, 0 failed (incl. daemon/service parse tests) |
| UI check/tests | `node ui/scripts/check-ui.mjs`, `npm --prefix ui test` | `UI_CHECK_OK (394 source files)`, 312 UI tests passed |
| Windows cross-check | `cargo check -p fnscope-daemon -p fnscope --target x86_64-pc-windows-gnu` | passed |
| CLI service smoke | temp `HOME`/`FNSCOPE_DB`: `fnscope service install`, `doctor --json`, `status`, `open tests/fixtures/sample_app`, `draft list --path ... --json`, `service uninstall` | all passed; autostart file written/removed, daemon started/stopped, tokenized discovery used; `draft list` forwarded with token and returned `{"drafts":[]}` |
| Format/modularity/culture | `cargo fmt --all -- --check`, `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh` | rerun in final gate (draft run: `MODULARITY_OK`, `CULTURE_OK`) |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final stack integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI and Tauri install, then `bash scripts/check-surfaces.sh` | recorded after merge/install |

## Lifecycle

- [x] Foreground daemon starts, writes discovery, serves health/authenticated status/UI root, stops cleanly, removes discovery and releases lock (`daemon_lifecycle.rs`; CLI smoke).
- [x] Second daemon start reuses healthy daemon (`daemon_lifecycle.rs` `AlreadyRunning`).
- [x] Stale discovery (dead port/old schema) is replaced atomically (`daemon_lifecycle.rs`).
- [~] Daemon autostart adapters implemented for Windows Task Scheduler, Linux/WSL systemd-user with XDG fallback, and macOS LaunchAgent; WSL temp-HOME XDG install/uninstall verified and Windows cross-compiles. Live login autostart on Windows/macOS remains platform surface checks.
- [x] `fnscope service stop` stops the daemon; `uninstall` removes autostart (CLI smoke).

## Continuity

- [ ] Start an assistant turn, kill UI/window/terminal: turn finishes in daemon; reopening UI reattaches to transcript and live scope — daemon owns the same `WorkspaceServer`/store and recovery path; live assistant-turn test remains a browser/desktop surface check.
- [ ] Watcher countdown runs while UI closed; prompt dispatches once if fresh — existing server watcher coordinator runs inside daemon lifetime; live watcher run not repeated here.
- [~] Catch-up/kill/restart: startup calls `Store::interrupt_dangling_turns`, server startup expires active watcher claims with notices and leaves suspended turns pending explicit Resume/Discard; hard kill -9 sidecar orphan reconciliation remains a hardening follow-up.
- [ ] SSE reconnect after daemon restart/network blip resumes/hydrates — existing SSE/client UI unchanged; browser surface check pending.

## Security

- [x] Loopback bind by default (`DaemonConfig` default `127.0.0.1:0`); non-loopback bind requires explicit `--host`.
- [x] Mutating routes and `/api/*` reject missing/wrong token; `/api/health` stays readable; token file is `0600` on Unix (observed in CLI smoke); logs record lifecycle only and never print token/API keys.
- [x] Matching token on root URL sets `fnscope_token` HttpOnly SameSite=Strict cookie; Bearer, `X-Fnscope-Token` and cookie paths unit-tested.
- [x] Host/Origin/site guard still runs before auth; existing server guard tests unchanged.
- [x] Existing workspace containment/permission checks pass (workspace tests in `verify-local.sh`).

## Operations

- [x] Health adds `pid`, `schema`, `uptimeMs`; authenticated `/api/daemon/status` reports pid/version/schema/uptime/bind/authRequired/activeTurns/watcherClaims/opencode readiness.
- [x] Daemon log rotates at 2 MB (`prepare_log`); graceful shutdown stops server/engines and removes discovery/lock; `DaemonSupervisor` exposes bounded child shutdown and 5-attempt capped backoff.
- [~] Upgrade/backup: store migrations stay transactional and schema mismatch is rejected by discovery validation; automatic pre-migration backup is deferred to hardening.
- [~] Windows Task Scheduler and macOS LaunchAgent adapters are compile-checked/template-tested; live login checks are platform-specific.

## Gates and surfaces

- Targeted daemon/server/CLI tests and `daemon_lifecycle` integration pass; UI tests pass; `verify-local.sh` and four-surface install/check are orchestrator gates recorded after commit/merge.
