# PRD-TRD — session-aware agent terminal (item 3)

## Goal

Let the assistant run, answer and inspect PTY sessions without hijacking the user's terminal or
sending raw ANSI noise to the model.

## Behaviour

- `terminal.run { command, sessionId?, timeoutMs? }` is destructive.
  - Without a session: creates an agent session, polls until exit/timeout, returns
    `{status, sessionId, exitCode?, digest?, tail}`.
  - With a session: writes `command + \r`, waits briefly, returns `running|awaiting_input` + tail.
- `terminal.send { sessionId, input }` is destructive and waits for Allow. User typing in that
  session cancels the pending chip and labels it "You took over this prompt".
- `terminal.read { sessionId, lines? }` returns the stripped tail (default 25, max 100).
- Chips store `data` and render digest/tail inside the chip, with a `Show Terminal` button.
- Show Terminal selects the session without focusing the xterm input.
- The server assistant allowlist and contract §27 expose the same verbs.

## Non-goals

- No automatic prompt detection inside the server.
- No raw PTY text in chat or model context.
- No remote terminal.
- No session replay.

## Acceptance

1. Catalog validation accepts the three verbs and rejects missing ids/input.
2. `send` and `run` are destructive; `read` is not.
3. A run without a session creates one and returns a digest after exit.
4. A run with a session writes `\r` and returns a tail.
5. Chip data survives dispatch and renders digest/tail; Show Terminal sets the uiState keys.
6. A takeover event cancels a matching pending send chip.
7. Server allowlist includes the verbs; contract §27 is additive.
8. UI tests, UI check, build and assistant Rust tests pass.

## Evidence

`docs/features/agent-terminal/VERIFY-agent-terminal.md`.
