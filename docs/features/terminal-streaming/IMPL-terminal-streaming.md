# IMPL — live terminal output (2026-12-09)

## Rust desktop

`apps/desktop/src-tauri/src/terminal.rs`

- `RunState` holds pending text, captured bytes, truncation, done/code/cwd/invalidate,
  cancellation and a `cancel` flag.
- `start(command, cwd, run)`:
  - `cd` / empty resolve synchronously to a finished `StartResult`.
  - otherwise spawn the shell with piped stdout/stderr, then a reader thread per stream pushes
    `(channel, bytes)` into an mpsc queue.
  - a monitor thread drains the queue into `pending` (capped), watches `try_wait`, honours the
    120 s timeout and the cancel flag, then marks `done` with the final code.
- `poll(run)` drains only the pending text plus the final metadata.
- `cancel(run)` sets the flag; the monitor kills the child.
- `terminal_run` stays for compatibility.

`apps/desktop/src-tauri/src/main.rs`

- `DesktopState.terminal_runs: Mutex<HashMap<String, terminal::RunCell>>`.
- New commands `terminal_start`, `terminal_poll`, `terminal_cancel`; registered in the handler.
- `terminal_start` inserts the run, and removes it if spawning fails.

## UI

`ui/src/terminal/Terminal.tsx`

- `run` uses `terminal_start`; `cd`/empty finishes immediately.
- Poll loop with `window.setTimeout(120)`; each poll appends new text to `entry.raw` and a raw
  document, so the row streams.
- Final poll formats the accumulated output with the existing `formatTerminalOutput`, sets code,
  duration, truncation and workspace invalidation.
- A Stop button calls `terminal_cancel`; the running notice is replaced by the live raw block.
- All timers are cancelled on unmount/clear.

## Tests

- Rust: `cd` is synchronous; a spawned `echo`/print command ends with its text; cancel and cap
  paths are unit-tested where they do not need a GUI.
- UI tests: pure `appendLiveText`/`pollDelay` helper if extracted; otherwise the existing suite plus
  `UI_CHECK_OK`.
- Desktop gate: the CI `Desktop check` job.

## Decisions

- **Polling, not Tauri events.** The UI is a static bundle without `@tauri-apps/api`; polling three
  small commands is simpler and testable.
- **Raw first, format later.** Formatters expect a complete document; live text is honest raw
  output.
- **One run map keyed by run id.** It leaves the existing one-command model intact and makes Stop
  possible.
