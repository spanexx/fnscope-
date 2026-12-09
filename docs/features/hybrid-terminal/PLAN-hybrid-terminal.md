# Hybrid multi-terminal — optimized delivery plan

Source: the operator-supplied `hybrid_multi_terminal_agent_control_specification.md`.
This file rewrites the three supplied prompts against the actual repository. The spec remains the
intent record; this is the implementation contract.

## Goal contract

**Outcome.** The bottom terminal becomes a hybrid: persistent PTY tabs with real interactive
input, resize, `Ctrl+C` and `xterm.js` scrollback, plus the existing structured Cards runner. The
assistant can run, read and reply to terminal sessions without receiving raw ANSI noise.

**Evidence.**
- `cargo fmt --all -- --check`, `cargo test --workspace` in WSL Debian.
- `npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`.
- `bash scripts/check-culture.sh`.
- Browser/desktop facts: two PTY tabs, `cd` persists in one, `Ctrl+C` stops a command, Cards
  scrollback survives tab switches, agent digest has no escapes and obeys the 5/25-line and
  1,200-char rules.

**Scope.** `crates/fnscope-server` PTY registry/routes/SSE; `ui/src/terminal` hybrid panel;
`ui/src/actions`, `ui/src/assistant`, `ui/src/App.tsx`, `ui/src/state/uiState.ts`; packages and
`ui/build.sh`; contract and feature docs. Not in scope: a remote terminal, auth, file transfer,
shell integration beyond process exit, Windows ConPTY testing beyond compile.

**Authority.** Decisions inside this plan are delegated. A locked contract change, a destructive
migration, or a release/merge gate stops the work.

**Budget.** Two attempts per layer, then record the blocker and keep the lower stack green.

## Facts that change the supplied prompts

- The terminal is currently **desktop-owned**: `apps/desktop/src-tauri/src/{main,terminal}.rs`
  runs `terminal_run` / `terminal_start` / `terminal_poll` / `terminal_cancel`. The server has no
  terminal module. This plan moves PTY sessions to `fnscope-server` so the browser and desktop share
  them; the Cards runner stays on the desktop command for structured `DONE`/History/Raw output.
- `AppState` is `pub(crate)` in `crates/fnscope-server/src/lib.rs:92` and is built in `AppState::new`.
  New state must be added there and in the test helpers that construct it.
- `build_router` is `lib.rs:164`; every route sits behind `security_guard` (`lib.rs:228`), which
  already rejects foreign Host/Origin. PTY routes inherit that; do not add a second auth scheme.
- CSP is `connect-src 'self'` (`lib.rs:51`), so SSE to the same origin is allowed; `worker-src 'none'`
  means no xterm worker or addon that needs one. Use the main-thread xterm build.
- `tokio-stream` is currently `"0.1"` in the server manifest; `BroadcastStream` needs the `sync`
  feature. `axum` already has SSE support.
- The UI is a static React bundle built by esbuild (`ui/build.sh`); there is no PostCSS import
  pipeline for `node_modules`. xterm CSS must be appended to `dist/app.css` in `build.sh`.
- Terminal state lives in `ui/src/state/uiState.ts` (`terminalOpen`, `terminalHeight`,
  `terminalMaximized`, `terminalHistory`) and is persisted. Add the selected tab/session there so
  `Show Terminal` from a chip can open a specific session.
- The terminal component is one pane with Cards entries; `Terminal.tsx` already streams a single
  command (PR #17) via `terminal_start/poll/cancel`. That path remains the Cards tab.
- The action bus catalog is `ui/src/actions/types.ts:180+`; today `terminal.run` only validates
  `{command}` and the handler opens the panel and queues the command. The server's assistant
  allowlist (`crates/fnscope-server/src/assistant.rs`) must learn the new actions too.
- Assistant chips are rendered in `AssistantPanel.tsx::renderTurnActions`; there is no terminal
  focus callback yet. Add one rather than reaching into App state from the panel.
- Browser automation cannot grant microphone or PTY keystrokes reliably; unit tests and browser
  tabs/session facts cover the UI, and curl covers PTY write/read.

## Optimized Prompt 1 — PTY session registry (stack item 1)

```
Feature: server-owned PTY session registry and routes (stack item 1).

Repo: fnscope. Base on origin/main 57b4071. Work only in this worktree. Read AGENTS.md,
docs/contract/rust-api.md, crates/fnscope-server/src/lib.rs and the existing
apps/desktop/src-tauri/src/terminal.rs for the command semantics you are replacing.

1. Dependencies
- Add portable-pty 0.9 and base64 0.22 to [workspace.dependencies]; use them in fnscope-server.
- Change fnscope-server's tokio-stream to { version = "0.1", features = ["sync"] }.

2. Modules (crates/fnscope-server/src/terminal/)
- ansi.rs: byte-level strip_ansi (CSI, OSC, DCS/PM/APC, charset), clean_lines (carriage-return
  redraw + backspace), AnsiBuffer (64 KiB rolling raw, last 400 lines), and digest(command, code,
  durationMs) with exit 0 => last 5 lines, non-zero => last 25, hard cap 1,200 chars.
- session.rs: open a PTY with portable-pty native_pty_system; spawn a shell (FNSCOPE_TERMINAL_SHELL,
  else Windows powershell.exe, else $SHELL or /bin/sh). Command sessions use -lc / -Command / /C
  based on the shell family. Capture master reader, writer, child and resize handle. A reader thread
  appends raw bytes to AnsiBuffer and broadcasts them; a watcher thread marks Exited and records the
  code. kill() closes the child. Never panic on a dead session.
- mod.rs: SessionRegistry keyed by sessionId. Session { id, title, owner(user|agent), status(idle|
  running|awaiting_input|exited), exitCode, startedAt, buffer, writer, master, child, broadcast,
  done watch }. Create/list/get/input/resize/read/remove; per-session broadcast for SSE; output tail
  capped at 1,200 chars; session count capped (32) and ids validated.

3. Routes in build_router (all behind the existing security_guard)
- **Loopback only.** Because `--host 0.0.0.0` accepts foreign IP Hosts and Origin-less clients,
  every terminal handler returns 403 unless `state.bind.ip().is_loopback()`. No remote shell.
- POST /api/terminal/sessions { owner, title?, command?, cwd?, rows?, cols? } -> session view.
- GET /api/terminal/sessions -> { sessions: [...] }.
- POST /api/terminal/sessions/{id}/input { input } -> 204.
- POST /api/terminal/sessions/{id}/resize { rows, cols } -> 204.
- GET /api/terminal/sessions/{id}/output?lines=25 -> { sessionId, status, exitCode, command,
  digest, durationMs, text }; digest/duration are null until the command exits.
- DELETE /api/terminal/sessions/{id} -> 204; kill the process group where the platform allows and
  remove.
- GET /api/terminal/sessions/{id}/stream -> SSE. event: output, data: base64 raw bytes;
  event: status, data: {status,exitCode}; 15 s keep-alive. Subscribe before returning so no bytes
  are lost between connect and first event.
- Add AppState.terminal: Arc<terminal::SessionRegistry>; update every AppState constructor in tests.
- `SessionStatus::AwaitingInput` serializes as `awaiting_input` (explicit serde rename), and
  `Session` stores `command` so the output route can build the digest after exit.

4. Terminal run semantics for the agent path (used by item 3 later)
- A command session is a one-off PTY running the command through the shell. `run` waits up to
  timeoutMs (default 30 s, cap 120 s) for exit; on exit return { status:"done", sessionId, exitCode,
  digest, durationMs }. On timeout return { status:"awaiting_input" if the tail matches
  /(password|continue|\[y\/n\]|\(y\/n\)|press any key|>\s*$)/i else "running", sessionId, tail }.
- Targeting an existing session writes command + "\n" and returns running with the tail after a
  short quiet window; completion there is detected by terminal.read, not guessed.
- Do not add `terminal.run` HTTP route in this item; expose run through item 3's action handler
  using create + wait. (This keeps the route set identical to the spec and the action semantics in
  the action layer.)

5. Verification
- Unit tests: strip_ansi, CR spinner, backspace, digest 5/25, 1,200 cap; registry create/list/
  read/input/resize/remove; command session exits and digest has no ESC; prompt detection.
- Route tests: create/list/input/resize/output/delete/stream with the real router; 404 for an
  unknown id; session cap; host/origin guard still rejects foreign hosts.
- cargo fmt --all -- --check; cargo test --workspace; bash scripts/check-culture.sh.
- Contract §26 (additive routes/state limits). No version bump, no installer rebuild.
```

## Optimized Prompt 2 — hybrid tabs with xterm.js (stack item 2)

```
Feature: multi-tab PTY UI beside Cards (stack item 2, base = feat/pty-sessions).

Repo: fnscope. Keep the existing Cards runner and PR #17 streaming intact.

1. Dependencies and build
- ui/package.json: add @xterm/xterm and @xterm/addon-fit (pin the current versions).
- ui/build.sh: after Tailwind, append node_modules/@xterm/xterm/css/xterm.css to dist/app.css.
- Do not add a worker; CSP is worker-src 'none'. xterm runs on the main thread.

2. State and API
- ui/src/state/uiState.ts: add terminalTab: 'cards'|'pty' and terminalSessionId: string|null;
  defaults **'pty'** and null; normalize and persist them. PTY is the default because manual typing,
  `vim`, `htop`, `ssh` and `git add -p` need a real terminal; Cards stays pinned and available.
- On first open with no session, create one user shell and select it. If creation fails, select
  Cards and show a plain tab-strip alert.
- ui/src/api.ts (or a small terminal client module): listTerminalSessions, createTerminalSession,
  writeTerminalInput, resizeTerminalSession, deleteTerminalSession, fetchTerminalOutput, and an
  EventSource helper for /stream. Requests throw ApiError like the rest.
- Types in ui/src/lib/types.ts: TerminalSessionView, TerminalOwner, TerminalStatus, TerminalOutput.

3. Components
- ui/src/terminal/PtyTerminal.tsx: one xterm instance per sessionId. Mount once, keep hidden with
  CSS when inactive, fit with addon-fit and a ResizeObserver, send onData to /input (this includes
  \x03 for Ctrl+C), send rows/cols to /resize, subscribe to SSE output (base64 -> Uint8Array ->
  term.write) and status. On mount, seed the terminal from the stripped output tail so a reopened
  tab is not blank. Dispose only when the session closes.
- ui/src/terminal/TerminalTabs.tsx: slim tab strip in the terminal header. Tabs: user/agent PTY
  sessions with title, owner badge, status dot, close; `+` creates a user shell; pinned Cards tab.
  Switching tabs writes terminalTab/terminalSessionId to uiState. Closed sessions remove their tab.
- ui/src/terminal/Terminal.tsx: keep the existing Cards body exactly as the Cards tab; add the PTY
  tab container and tab strip. The terminal header height/resizing/maximize stays. When no session
  exists, create one user shell and select it; a failure keeps Cards selected and shows a plain
  alert in the tab strip.
- ui/src/terminal/takeover.ts: tiny pub/sub for "user typed in session X". PtyTerminal emits on
  first manual key, Terminal forwards it, AssistantPanel uses it to cancel a matching pending
  terminal.send confirmation.

4. Verification
- UI tests for tab/session normalization, takeover event payload, and PTY gate helpers.
- Browser: two tabs, cd in one persists, second stays independent, Ctrl+C stops a looping command,
  Cards tab keeps its scrollback/entries when switching back, no console errors.
- npm --prefix ui test; node ui/scripts/check-ui.mjs; bash ui/build.sh.
```

## Optimized Prompt 3 — session-aware agent terminal verbs (stack item 3)

```
Surgical change: terminal.run / send / read for the operator (stack item 3, base =
feat/terminal-tabs).

1. Catalog (ui/src/actions/types.ts)
- terminal.run: { command, sessionId?, timeoutMs? } destructive; returns
  { status, sessionId, exitCode?, digest?, tail? }.
- terminal.send: { sessionId, input } destructive; preview names the session and the exact bytes.
- terminal.read: { sessionId, lines? } read-only; default 25, max 100.
- Keep terminal.open. Update summaries/previews and the allowlist in the server assistant parser
  (crates/fnscope-server/src/assistant.rs) to the same set.

2. Handlers (App.tsx)
- terminal.run without sessionId: create an agent PTY via the API with the command, poll until the
  server reports done or the action timeout; return the server result. Do not steal focus.
- terminal.run with sessionId: write command + newline, wait a short quiet window, return running
  with tail.
- terminal.send: write input; requires the bus Allow gate. User typing in that session cancels the
  pending chip through the takeover pub/sub.
- terminal.read: fetch output tail and return it.
- Terminal action chips get a "Show Terminal" button for run/send/read results. It opens the panel
  and selects the session without focusing the xterm input during a background run. Agent runs
  never change terminalTab/terminalSessionId by themselves.
- Contract: add §27 (additive) for terminal.send/read/run arguments and the §23 allowlist extension;
  cite it in the pack before committing.

3. UI
- AssistantPanel: render the result digest/tail inside the chip, not as free chat prose; Show
  Terminal calls a new App callback that sets terminalOpen/terminalTab/terminalSessionId.
- A takeover event from the session cancels a matching confirmation chip and shows "You took over
  this prompt" on the chip. No assistant message is injected.

4. Verification
- Unit tests: validation for all three, destructive gating for send/run, digest formatting,
  confirmation cancellation, Show Terminal callback.
- Browser/desktop: assistant runs `printf hello` agent-side, chip shows digest with exit 0; assistant
  runs a prompt command, chip says awaiting_input, Allow sends `y`, Cancel leaves the session; user
  typing cancels a pending send.
- Gate: npm --prefix ui test; node ui/scripts/check-ui.mjs; bash ui/build.sh;
  bash scripts/check-culture.sh; cargo fmt/test.
```

## Stack layout

| Order | Branch | Base | Pack |
|---|---|---|---|
| 1 | `feat/pty-sessions` | `main` (`57b4071`) | `docs/features/pty-sessions` |
| 2 | `feat/terminal-tabs` | `feat/pty-sessions` | `docs/features/terminal-tabs` |
| 3 | `feat/agent-terminal` | `feat/terminal-tabs` | `docs/features/agent-terminal` |

Do not merge, tag, rebuild installers or bump the version. The user is handling PR #17 separately.

## Rejected alternatives

- **Desktop-only PTY.** Keeps the browser lane dead and makes `terminal.send` impossible to test
  without Tauri. Rejected in favour of a server registry.
- **WebSocket for streaming.** SSE is already same-origin, one-way raw bytes are all the UI needs,
  and `EventSource` avoids a handshake client. Input uses POST.
- **One shell with sentinel markers.** Fragile across PowerShell/cmd/bash and prompts. Rejected:
  command runs get their own PTY; user tabs are persistent shells.
- **Passing raw PTY text to the model.** Rejected by the spec and by token cost; only stripped
  digests/tails leave the server.
- **Switching the Cards runner to the server.** Cards is working and desktop-specific; the PTY tab
  is additive.
