# IMPL — session-aware agent terminal (item 3)

## Actions

- `ui/src/actions/types.ts`
  - `terminal.run` adds optional `sessionId` and `timeoutMs`; destructive.
  - `terminal.send { sessionId, input }` destructive with an exact-bytes preview.
  - `terminal.read { sessionId, lines? }` read-only; lines clamp 1..100.
- `crates/fnscope-server/src/assistant.rs`: allowlist adds send/read and keeps run.

## Runtime

- `ui/src/terminal/agent.ts`
  - `runTerminalCommand(api, args, timing?)`: no session -> create an agent session with the
    command, poll output every 150 ms until exited or timeoutMs (30 s default, 120 s cap); return
    status/exitCode/digest/tail. With session -> write `command + "\r"`, wait 400 ms, read tail.
  - `sendTerminalBytes(api, args, timing?)`: write exact input (Allow gate is the bus).
  - `readTerminalTail(api, sessionId, lines?)`: fetch output tail, clamp 1..100 (default 25).
  - The API adapter and timing are injected, so handler-level tests cover create/poll/exit,
    timeout classification, targeted writes and exact send bytes without a browser.
- `ui/src/App.tsx` binds the adapter to `createTerminalSession`/`fetchTerminalOutput`/
  `writeTerminalInput` and delegates the three handlers to `agent.ts`.
  - `onShowTerminal`: set uiState terminalOpen/terminalTab/terminalSessionId; no focus.
- `ui/src/terminal/Terminal.tsx`: a requested session missing from `ptySessions` triggers one
  bounded re-list; the fresh rows merge into the tab list and the requested id is kept. Only a
  server-confirmed miss falls back to the first tab.
- `ui/src/terminal/PtyTerminal.tsx`: activating a tab fits it; xterm focus follows the explicit
  `focusOnActivate` boolean from a tab click, never a programmatic `terminalSessionId` change.
  Roving keyboard navigation keeps focus on the tab strip.
- `ui/src/terminal/takeover.ts`: every real key/paste in an agent session reports takeover, so each
  successive send prompt can be cancelled; xterm protocol replies still never report.

## Chips

- `ActionChip.data?: unknown`; `applyChipOutcome` retains `outcome.data`.
- `AssistantPanel.renderTurnActions` renders the `digest` first and then the `tail` inside the chip,
  plus a `Show Terminal` button when data has `sessionId`.
- The takeover subscription cancels every matching `terminal.send` confirmation, not just the first.

## Contract

- `docs/contract/rust-api.md` §27 (additive): run/send/read arguments, statuses, digest/tail rules,
  and the §23 allowlist extension.

## Decisions

- **Bounded polling, not SSE** in the action handler: the action needs a terminal result, not a
  viewport stream.
- **No auto-focus.** Show Terminal is explicit.
- **Digest then tail in the chip.** Keeps chat readable and the evidence attached to the action.

## Gate

`npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
`cargo fmt --all`, `cargo test -p fnscope-server --lib assistant`, `bash scripts/check-culture.sh`.
