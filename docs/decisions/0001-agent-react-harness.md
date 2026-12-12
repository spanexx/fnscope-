# D-29 — Server-owned ReAct harness for the assistant

Status: Accepted (P0 shipped in the `feat/agent-p0` stack layer)
Date: 2026-12-11
Supersedes: the one-shot prose-plus-fence assistant loop

## Context

The assistant currently asks the model once and returns prose plus a fenced action list. The
browser executes the actions. The model never observes a tool result, cannot repair invalid
arguments, and cannot loop. `workspace.refresh` reloads the manifest rather than rescanning source;
codegen emits typed stubs; invoke defaults to `simulate`.

## Decision

Move state-mutating tool execution and the ReAct loop into the server. Persist each turn as an
Execution Scope with an append-only event log; stream events to the existing `#sN` UI. Keep pure UI
navigation as UI-projected envelopes. Keep `s<assistantSeq>` scope ids and the 50K memory builder.

P0 ships the durable scope/event schema, the per-scope event route, and historical `actions_json`
projection. Later layers add the pure engine, native tools, permissions, mutation tools and
delegation.

## Why

- A ReAct loop requires observations before the next model step.
- A typed tool registry replaces unstated JSON guessing.
- Server-owned permissions can suspend and resume the same call instead of ending the turn.
- An append-only log makes the scope replayable and the UI projection honest.

## Alternatives rejected

- Keep execution in React and add more prompt examples: cannot feed observations back; still
  guesses schemas.
- One giant server endpoint that runs everything without events: loses live steps, replay and
  permission pauses.
- New scope sequence separate from `#mN`: breaks the 0.16.4 durable pairing.

## Consequences

- Store schema 9 is additive; older clients ignore the new route.
- The UI keeps the action-chip fallback until the event stream is live.
- The 50K prompt budget remains authoritative; the event log is not pasted into prompts.
