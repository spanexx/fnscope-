# VERIFY — PTY session registry (item 1)

## Commands and real output

- `cargo fmt --all -- --check` → clean.
- `cargo test -p fnscope-server --lib terminal` (worker) → **14 passed, 0 failed**.
- `CARGO_BUILD_JOBS=1 cargo test --workspace` → **525 passed, 0 failed**.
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

## Files

`crates/fnscope-server/src/terminal/{ansi,session,mod}.rs`,
`crates/fnscope-server/src/lib.rs`, `Cargo.toml`, `crates/fnscope-server/Cargo.toml`,
`Cargo.lock`, `docs/contract/rust-api.md` §26, `docs/features/{pty-sessions,hybrid-terminal}/`.
