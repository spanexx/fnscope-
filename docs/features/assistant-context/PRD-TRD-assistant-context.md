# PRD-TRD — contextual assistant mentions (prototype)

## Goal

Make the assistant a compact, on-demand layer over the workspace. A user can mention a function,
input, caller or step without writing a canned question, then ask one question about those items.

## Behaviour

- The assistant dock is closed by default.
- One right panel at a time: Assistant or Invoke.
- Mention buttons are visible on hover/focus, not permanently.
- Mentioning adds a context chip; the composer is focused, not prefilled.
- Multiple mentions combine; duplicates are ignored.
- Sent user turns keep their mention chips.
- The request adds a short “user explicitly mentioned …” note before the typed question.
- Context remains bounded to the selected function and direct neighbours.
- Keyboard: Escape closes the dock; existing shortcuts remain.

## Non-goals

- On-demand graph retrieval.
- A new server route or store schema.
- A command palette.
- Multi-hop agent loops.

## Acceptance

1. Clicking a step mention adds `Step N` to Context and leaves the composer empty.
2. Clicking an input adds `Input x` alongside it.
3. Removing a chip removes it from the next request.
4. Sending with chips shows the chips under the user message.
5. Opening Invoke closes Assistant and vice versa.
6. Default workspace shows no right panel.
7. UI builds and helper tests pass.
