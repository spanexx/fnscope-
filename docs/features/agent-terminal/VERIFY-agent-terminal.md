# VERIFY - session-aware agent terminal (item 3)

## Commands and real output

Run in WSL Debian from the worktree root, after the timeout-classifier edit and a fresh build.

- `npm --prefix ui test` -> `# tests 93`, `# pass 93`, `# fail 0`.
- `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (130 source files)`.
- `bash ui/build.sh` -> `Done in 2477ms`; `dist/app.js` 1,132,859 bytes, `dist/app.css` 55,451
  bytes.
- `cargo fmt --all` -> no output (clean).
- `CARGO_BUILD_JOBS=1 cargo test -p fnscope-server --lib assistant` -> `25 passed; 0 failed`;
  `terminal_verbs_are_allowlisted` is among them.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.

## What the gates cover

- Catalog: `terminal.run` takes `{command, sessionId?, timeoutMs?}`; `send` takes
  `{sessionId, input}`; `read` takes `{sessionId, lines?}`. Missing ids/input, wrong types and
  empty send input are rejected; `send` and `run` are destructive, `read` is not.
- Handler: a no-session run creates an agent command session, polls its stripped output every
  150 ms until exit or timeout (30 s default, 120 s cap), and returns
  `{status, sessionId, exitCode?, digest?, tail}`. A timeout is labeled by
  `terminalTimeoutStatus(tail)`; an observed exit stays `done`.
- Targeted run writes `command + "\r"`, waits 400 ms and returns the tail. `send` writes the exact
  bytes with no newline. `read` clamps lines to 1..100 (default 25).
- Chip: `data` survives dispatch; only terminal chips render the result block; digest is preferred
  over the tail. `Show Terminal` sets `terminalOpen/terminalTab/terminalSessionId` only from the
  user click; the action handlers never change tab, selection or focus.
- Takeover: a manual key in the target agent session cancels a matching pending `terminal.send`
  chip with "You took over this prompt".
- Server: `terminal.{open,run,send,read}` is in the §23 allowlist; §27 was added; the system
  prompt names the three verbs.

## Not run in this worker

- Real browser/desktop smoke (assistant runs `printf hello`, a prompt command reaches
  `awaiting_input`, Allow/Cancel, typing cancels a pending send). The unit tests cover the pure
  pieces; a live PTY needs a running server and a real assistant turn.
- No version bump, merge, push or tag; the orchestrator rebases the stack.

## Notes

- `cargo test` emits one pre-existing `dead_code` warning for `Session::wait_done` in
  `crates/fnscope-server/src/terminal/session.rs`; it is item 1 code, not this change.
- Item 2 restricts takeover events to agent-owned tabs; the send flow this item adds targets agent
  sessions, so that boundary remains unchanged.
