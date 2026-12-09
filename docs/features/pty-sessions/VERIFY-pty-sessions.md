# VERIFY — PTY session registry (item 1)

## Commands and real output

- `cargo fmt --all -- --check` → clean.
- `cargo test -p fnscope-server --lib terminal` (final) → **22 passed, 0 failed**.
- `CARGO_BUILD_JOBS=1 cargo test --workspace` → **533 passed, 0 failed**.

## Review fixes (DeepSeek Free review)

- `done.send_replace(true)` so an exit before `wait_done` subscribes is not lost.
- The watcher waits for reader EOF (≤1 s) before marking exited, so digest/tail and SSE status do not
  overtake the last bytes.
- SSE sends an initial `status`, an explicit `gap {"missed":n}` on broadcast lag, and closes
  gracefully.
- Real-router tests for create/list/input/resize/output/delete/stream, unknown-id 404, session cap;
  the user shell test uses `\r` and asserts executed output.
- A provided `cwd` that is not a directory returns 400 before spawning.
- `npm --prefix ui test` → **86 passed**; `UI_CHECK_OK (127 source files)`; `ui/build.sh` unchanged
  assets (`dist/app.js` 770000).
- `bash scripts/check-culture.sh` → `CULTURE_OK`.

## HTTP / PTY smoke (real server on `:4349`)

- `POST /api/terminal/sessions {"owner":"agent","command":"printf pty-ok"}` →
  `{"id":"term-1-…","owner":"agent","status":"running","command":"printf pty-ok"}`.
- `GET …/output?lines=25` →
  `{"status":"exited","exitCode":0,"durationMs":51,"digest":"printf pty-ok · exit 0 · 51 ms\npty-ok","text":"pty-ok"}`.
- User shell: `POST create` then `POST input {"input":"echo shell-ok\r"}` → 204; output tail:
  `spanexx@spanexx:~$ echo shell-ok\nshell-ok\nspanexx@spanexx:~$`.
- SSE: `GET …/stream` emits `event: status` with `{"exitCode":0,"status":"exited"}`. The stream is
  live-only; the initial screen is reconstructed from the output tail by the UI.
- `DELETE` both sessions → 204.
- Non-loopback: server bound to `0.0.0.0:4350`; `GET /api/terminal/sessions` →
  **403** `{"error":"terminal routes require a loopback listener"}`.

## Unit coverage

ANSI CSI/OSC/charset stripping; CR spinner; CRLF keeps text; backspace; digest newest 5/25 and
1,200-char cap; command session exit/digest; user shell input/tail/resize; list order; status/owner
wire names; `awaiting_input` serialization; loopback guard.

## Risks stated honestly

- SSE does not replay the buffer; the UI must seed from `output` before attaching. Color/raw bytes
  produced before the SSE connect are not replayed.
- Windows process-tree teardown is compile-checked only; Unix uses `killpg`, Windows uses the child
  handle.
- `Session::wait_done` is unused until item 3; it carries a dead-code warning.
- No version bump, tag or installer rebuild.

## Windows verification (0.14.1 hotfix)

The 0.14.0 Windows build listed live PowerShell sessions with zero output, ignored input, and never
finished agent commands. Root cause: portable-pty 0.9.0 creates ConPTY with
`PSEUDOCONSOLE_INHERIT_CURSOR`; ConPTY emits `ESC[6n` at startup and stalls the child until the host
answers. `Session::spawn` now writes `ESC[1;1R` before starting the child.

Real Windows 10/11 build 26300, cross-built binary
(`cargo build -p fnscope --target x86_64-pc-windows-gnu --release`):

- First user session returned the PowerShell prompt within 4 s; the output route reported
  `status=idle` with non-empty text.
- Browser keystrokes `1+1` printed `2`; `echo fix-ok` printed `fix-ok`.
- Agent command `Write-Output agent-fix-ok`: `status=exited`, `exit=0`, `1462 ms`, digest and
  `agent-fix-ok` tail.
- Browser first open created a fresh `powershell` tab and rendered the prompt.

The Windows-only test `windows_shell_produces_output_without_a_cursor_stall` fails if no output
arrives within ten seconds. It cannot run in the WSL lane; run it on a Windows toolchain when
touching the ConPTY spawn path.

## Files

`crates/fnscope-server/src/terminal/{ansi,session,mod}.rs`,
`crates/fnscope-server/src/lib.rs`, `Cargo.toml`, `crates/fnscope-server/Cargo.toml`,
`Cargo.lock`, `docs/contract/rust-api.md` §26, `docs/features/{pty-sessions,hybrid-terminal}/`.
