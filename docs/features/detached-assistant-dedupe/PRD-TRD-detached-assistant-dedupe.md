# PRD-TRD - detached assistant prompt dedupe

Status: Implemented

## Behavior

`mergeTurnsByIdentity` in `ui/src/assistant/turnMerge.ts` now precomputes
`pairedArchivedPrompt` for incoming unsequenced user turns: if the next incoming
assistant turn has a durable `seq` already present in the previous list, and
the nearest previous user turn before that assistant matches the optimistic
prompt text, the optimistic prompt merges into that archived user row.
Otherwise the unsequenced prompt is treated as a genuinely new turn and stays
visible.

This removes the bottom duplicate when hydration wins the race on opening a
detached assistant window, without collapsing a second identical prompt that
has not produced an assistant scope yet. No API or persistence changes.
