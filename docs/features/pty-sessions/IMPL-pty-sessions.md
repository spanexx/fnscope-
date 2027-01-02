# IMPL — PTY session registry (item 1)

## Files

- `crates/fnscope-server/src/terminal/ansi.rs` — byte-level `strip_ansi`, `clean_lines` (CR/backspace),
  rolling `AnsiBuffer` (64 KiB, 400 lines), `digest` (5/25 lines, 1,200 chars).
- `crates/fnscope-server/src/terminal/session.rs` — `Owner`, `SessionStatus` (explicit
  `awaiting_input` serde), `CreateRequest`, `SessionView`, `Session` with portable-pty master,
  writer, child, reader/watcher threads, broadcast events, done watch, `write`/`resize`/`kill`/
  `tail`/`digest`/`wait_done`.
- `crates/fnscope-server/src/terminal/mod.rs` — `SessionRegistry` (32 max, stable ids, list order),
  tests.
- `crates/fnscope-server/src/lib.rs` — `mod terminal`, `AppState.terminal`, loopback guard, six
  routes and handlers, SSE.
- `Cargo.toml` / `crates/fnscope-server/Cargo.toml` — portable-pty 0.9, base64 0.22,
  tokio-stream `sync`.
- `docs/contract/rust-api.md` §26.

## Shapes

- Create body: `owner`, optional `title`, `command`, `cwd`, `rows`, `cols`.
- Session view: `id`, `title`, `owner`, `status`, `exitCode`, `command`.
- Output: `sessionId`, `status`, `exitCode`, `command`, `digest`, `durationMs`, `text`.
- SSE: `output` (base64 raw) and `status` `{status,exitCode}`.

## Lifecycle

1. `SessionRegistry::create` reserves an id and calls `Session::spawn`.
2. `Session::spawn` opens a native PTY, spawns the shell/command, starts a reader thread
   (buffer + broadcast) and a watcher (exit code).
3. Input writes raw bytes to the master writer; resize updates the master.
4. Exit marks `exited`, records the code, broadcasts status and signals `done`.
5. Delete kills the process group (Unix) or the child (Windows), then removes the session.
6. Issue #182 lifecycle follow-up adds owner TTL cleanup, oldest-exited eviction at the 32 cap,
   process-tree teardown on shutdown/project removal and `terminal.close`; see
   `docs/features/terminal-lifecycle/` and contract §76.

## Decisions

- **Loopback only.** Every handler checks `state.bind.ip().is_loopback()`; otherwise 403. The
  existing Host guard is not enough on `0.0.0.0`.
- **Newest lines win the cap.** A 1,200-char digest keeps the header and the newest body text.
- **Command sessions are one-off.** Persistent shells are for users; command runs need a real exit
  code.
- **SSE is same-origin.** No WebSocket handshake; input is POST.
- **No raw output to the model.** Only digest/tail leaves the server.

## Gate

`cargo fmt --all -- --check`, `cargo test --workspace`, `bash scripts/check-culture.sh`.
No version bump or installer rebuild.
