# IMPL — session-aware agent terminal (item 3)

## Actions

- `ui/src/actions/types.ts`
  - `terminal.run` adds optional `sessionId` and `timeoutMs`; destructive.
  - `terminal.send { sessionId, input }` destructive with an exact-bytes preview.
  - `terminal.read { sessionId, lines? }` read-only; lines clamp 1..100.
- `crates/fnscope-server/src/assistant.rs`: allowlist adds send/read and keeps run.

## Runtime

- `ui/src/App.tsx`
  - `run`: no session -> create agent session with command, poll output every 150 ms until exited or
    timeoutMs (30 s default, 120 s cap); return status/exitCode/digest/tail. With session -> write
    `command + "\r"`, wait 400 ms, read tail, return running/awaiting_input.
  - `send`: write exact input (Allow gate is the bus).
  - `read`: fetch output tail.
  - `onShowTerminal`: set uiState terminalOpen/terminalTab/terminalSessionId; no focus.
- `ui/src/api.ts` adds a small run helper only if needed.

## Chips

- `ActionChip.data?: unknown`; `applyChipOutcome` retains `outcome.data`.
- `AssistantPanel.renderTurnActions` renders digest/tail inside the chip and a `Show Terminal`
  button when data has `sessionId`.
- Existing takeover subscription cancels a matching `terminal.send` confirmation.

## Contract

- `docs/contract/rust-api.md` §27 (additive): run/send/read arguments, statuses, digest/tail rules,
  and the §23 allowlist extension.

## Decisions

- **Bounded polling, not SSE** in the action handler: the action needs a terminal result, not a
  viewport stream.
- **No auto-focus.** Show Terminal is explicit.
- **Digest in the chip.** Keeps chat readable and the evidence attached to the action.

## Gate

`npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
`cargo fmt --all`, `cargo test -p fnscope-server --lib assistant`, `bash scripts/check-culture.sh`.
