# PRD-TRD — assistant operator actions (item 2)

## Goal

Turn the read-only assistant into a co-builder: one answer can explain and then execute a small,
validated set of workspace actions, while every destructive step waits for a click.

## Behaviour

- An assistant turn may carry zero to four `AssistantActionEnvelope`s.
- The server extracts one `fnscope-actions` fence, strips it from `answer`, validates each entry
  against a closed allowlist, drops invalid entries and caps at four.
- The request accepts an empty `fnId`; the response then carries `context.scopeOnly = true`.
- The UI re-validates every envelope, renders a chip per action, and executes in order.
- A destructive outcome renders Allow/Cancel; Cancel leaves the workspace untouched.
- A handler failure stays on its chip; later chips do not run.
- Existing explain/mentions/neighbour/blueprint behaviour is unchanged.

## Non-goals

- No new MCP tool schemas.
- No server-side action executor; the UI bus owns execution.
- No vision payload or voice (items 3 and 4).
- No automatic retry of a failed action.

## Acceptance

1. A valid fence is stripped from the visible answer and returned as actions.
2. Malformed or unknown entries are dropped without failing the answer.
3. More than four entries are capped at four.
4. An answer without a fence is byte-identical and has no `actions` field.
5. An empty `fnId` answers from scope context; an unknown non-empty `fnId` still returns 400.
6. A destructive envelope stops at Allow; Cancel performs no write.
7. Chips show queued/running/done/failed/confirmation-required and never throw.
8. Rust and UI suites pass, plus `UI_CHECK_OK`, a fresh build and `CULTURE_OK`.

## Evidence

`docs/features/assistant-actions/VERIFY-assistant-actions.md` with command output and browser facts.
