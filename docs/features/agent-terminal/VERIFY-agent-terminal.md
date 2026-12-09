# VERIFY - session-aware agent terminal (item 3)

## Commands and real output

Run in WSL Debian from the worktree root, after the review fixes and a fresh build.

- `npm --prefix ui test` -> `# tests 105`, `# pass 105`, `# fail 0`.
- `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (132 source files)`.
- `bash ui/build.sh` -> `Done in 1235ms`; `dist/app.js` 1,138,508 bytes, `dist/app.css` 55,477
  bytes.
- `cargo fmt --all` -> no output (clean).
- `CARGO_BUILD_JOBS=1 cargo test -p fnscope-server --lib assistant` -> `25 passed; 0 failed`;
  `terminal_verbs_are_allowlisted` is among them.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.

## What the gates cover

- Catalog: `terminal.run` takes `{command, sessionId?, timeoutMs?}`; `send` takes
  `{sessionId, input}`; `read` takes `{sessionId, lines?}`. Missing ids/input, wrong types and
  empty send input are rejected; `send` and `run` are destructive, `read` is not.
- Handler (`ui/src/terminal/agent.ts`, injected API adapter and fake clock):
  - A no-session run creates one agent session, reads once then polls every 150 ms, and returns
    `{status: done, exitCode, digest, tail}` once the fake session exits.
  - A timeout clamps `timeoutMs: 4` up to the 1 s floor, never overshoots the deadline, and labels
    the tail `awaiting_input` for a prompt else `running`.
  - A targeted run writes exactly `command + "\r"` and never creates a session.
  - `send` writes exactly the input bytes (`y`, no newline) and returns the tail.
  - `read` clamps to 1..100 (default 25) and passes that window to the API.
- Focus: `shouldFocusActivation` is false for a programmatic selection (`null` request), true for
  a direct tab selection, and false once that sequence is consumed. `PtyTerminal` no longer calls
  `focus()` from its active effect; only an unconsumed direct selection focuses. Show Terminal
  still sets only `terminalOpen/terminalTab/terminalSessionId`.
- Session list: `mergeTerminalSessions` keeps existing tabs, adds a session created while the panel
  is open, lets the server row win for a known id and never duplicates a tab. `Terminal.tsx` runs
  the one bounded re-list for a requested id that is missing from `ptySessions`, keeps the id, and
  falls back to the first tab only after the server confirms the miss; that effect is built and
  checked, not rendered in a DOM test.
- Chip: `data` survives dispatch; `terminalChipData` returns digest and tail separately, and the
  chip renders the digest first, then the tail.
- Takeover: every real key/paste in an agent session claims takeover (protocol replies still do
  not); two successive pending `terminal.send` prompts are each cancelled with "You took over this
  prompt".
- Cards cleanup: the unused `pendingCommand` prop and its replay guard were removed; the action
  bus terminal path is now `open` plus the three agent verbs, not a Cards queue.
- Server: `terminal.{open,run,send,read}` is in the §23 allowlist; §27 was added; the system
  prompt names the three verbs.

## Not run in this worker

- Real browser/desktop smoke (assistant runs `printf hello`, a prompt command reaches
  `awaiting_input`, Allow/Cancel, typing cancels a pending send). The unit tests cover the helpers
  with an injected API and fake clock; a live PTY needs a running server and a real assistant turn.
- No version bump, merge, push or tag; the orchestrator rebases the stack.

## Notes

- `cargo test` emits one pre-existing `dead_code` warning for `Session::wait_done` in
  `crates/fnscope-server/src/terminal/session.rs`; it is item 1 code, not this change.
- Item 2 restricts takeover events to agent-owned tabs; the send flow this item adds targets agent
  sessions, so that boundary remains unchanged.
