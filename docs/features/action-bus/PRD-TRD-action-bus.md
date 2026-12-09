# PRD-TRD — internal UI action bus (item 1)

## Goal

Give the assistant one deterministic way to drive the workspace without loading MCP tool schemas:
a validated four-verb envelope, a compact context header, and a dispatcher that owns safety gates.

## Behaviour

- Every envelope names `verb`, `action`, `args` and an optional `reason`.
- The catalog is closed for validation but ignores unknown extra keys, so later items can extend it.
- Destructive actions return `confirmation-required` until re-dispatched with `allow`.
- A handler error becomes a `failed` outcome; `dispatch` never throws.
- `dispatchAll` stops at the first confirmation or failure.
- The context header is one compact JSON line, valid even when ids are dropped by the cap.
- Blueprint actions call the existing REST routes and then refresh the visible list.
- `terminal.run` opens the terminal and queues the command through the panel's own submit path.

## Non-goals

- No LLM prompt or server protocol change in this item.
- No new store table, no schema migration.
- No viewport capture (item 3), no voice (item 4).
- No zoom or pan control; `focusBlock` selects and switches to the view that can show the block.

## Action catalog

| Verb | Actions |
|---|---|
| ui | switchView, selectBlock, openDrawer, closeDrawer, focusBlock, toggleTerminal |
| blueprint | upsertSchema, deleteSchema, upsertDraft, deleteDraft, wireEdge |
| workspace | checkBlueprint, applyFix, generateCode, scanProject, invokeFn |
| terminal | open, run |

`generateCode` defaults to `dryRun: true, overwrite: false`; only `dryRun: false` is destructive.

## Safety

- `blueprint.deleteSchema`, `blueprint.deleteDraft`, `workspace.generateCode` with `dryRun: false`,
  and `terminal.run` require confirmation.
- The preview names the object and the consequence, e.g. `Delete schema User (fails on referrers)`.
- Confirmation is an outcome, not a thrown error, so a caller can render it.

## Acceptance

1. A valid envelope for every catalog entry passes validation.
2. An unknown verb or action, a missing required arg, or a wrong enum fails validation.
3. Each destructive action returns `confirmation-required` without `allow` and runs with it.
4. A throwing handler returns `failed` and leaves the bus usable.
5. `dispatchAll` stops in order at the first gate.
6. The header serializes to valid JSON under the id/character caps.
7. `npm --prefix ui test`, `UI_CHECK_OK`, `ui/build.sh` and `CULTURE_OK`.

## Evidence

- `docs/features/action-bus/VERIFY-action-bus.md`
- Feature explanation: `docs/features/live-operator/PLAN-live-operator.md` prompt 1.
