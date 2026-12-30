# VERIFY — assistant orchestrator kernel

Pack: `assistant-orchestrator-kernel`

## Baseline (before slice 1 edits)

- `git status` clean in `main` worktree; only user untracked files outside tracked paths.
- Existing assistant turns table schema 34, `TurnController` startup marked dangling turns
  `interrupted`; no waits/questions/subagent message/repl snapshot tables.

## Evidence log

### Slice 1 — foundation

Commands and outputs are appended as slices complete. Final local CI replica and browser evidence
must be recorded here; a passing unit test alone is not enough for UI/runtime claims.
