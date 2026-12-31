# IMPL - detached assistant prompt dedupe

Status: Implemented

## Files

- `ui/src/assistant/turnMerge.ts`: extracted `turnText`, added
  `pairedArchivedPrompt`, precomputed paired optimistic snapshot turns in
  `mergeTurnsByIdentity`, and merged them into the archived user row.
- `ui/scripts/test-lib.mjs`: regression assertions for hydration-first +
  in-flight snapshot and for a legitimate repeated identical prompt.
- `docs/features/detached-assistant-dedupe/*`: this pack.
- `ui/dist/*`: rebuilt bundle.
