# VERIFY — live terminal output (2026-12-09)

## Commands and real output

- `npm --prefix ui test` → `# tests 86`, `# pass 86`, `# fail 0`.
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (127 source files)`.
- `bash ui/build.sh` → `dist/app.js 770000`, `dist/app.css 47906`.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.
- `rustfmt --edition 2021 --check apps/desktop/src-tauri/src/{main,terminal}.rs` → exit 0.
- `cargo test --workspace` → `CARGO_EXIT=0`, **511 passed, 0 failed**.

## Terminal module tests

The Tauri crate cannot build on this WSL box without `javascriptcoregtk-4.1`. The module was
compiled and tested in an isolated crate containing only `terminal.rs` and serde:

`cargo test --offline` → **10 passed, 0 failed**, including:

- `a_command_streams_its_output_before_exit` — a command prints `streamed` then sleeps 1 s; the poll
  loop records a non-empty chunk **before** `done`, proving output is not buffered until exit.
- `start_resolves_cd_without_a_process` — `cd .` is an immediate finished result.
- `cancel_ends_the_run` — Stop kills a sleeping command and reports `cancelled`.
- `output_cap_flags_truncation_without_panicking` — 256 KiB cap.

The full Tauri compile/desktop check is the CI `Desktop check` job; it was not runnable locally
because the WebKitGTK development package is absent.

## Browser lane

With the rebuilt server on `:4348`, toggling Terminal and running `echo hello` showed the existing
`Desktop only` callout, no Stop control, and zero console errors. The browser lane never calls
`terminal_start`.

## Behaviour

- The UI starts with `terminal_start`, then polls `terminal_poll` every 120 ms.
- Live text is stripped of ANSI and appended to the running row.
- On exit the accumulated text is formatted exactly as before; code, duration, timeout, truncation
  and workspace invalidation are preserved.
- Stop calls `terminal_cancel` and ends with `exit -1` plus `[cancelled]`.
- No PTY: prompts and interactive stdin remain unsupported.

## Remaining external gate

The full Tauri compile is the CI `Desktop check` job. This WSL box has no passwordless sudo and no
`javascriptcoregtk-4.1`, so the desktop crate cannot be compiled here. The terminal module itself
was compiled and its 10 tests passed in isolation.

## Files

`apps/desktop/src-tauri/src/terminal.rs`, `apps/desktop/src-tauri/src/main.rs`,
`ui/src/terminal/Terminal.tsx`, `ui/dist/*`, `docs/features/terminal-streaming/`.
