# IMPL — internal UI action bus (item 1)

## Files

- `ui/src/actions/types.ts` — verbs, catalog, argument rules, validation, destructive check,
  human summaries and confirmation previews. Pure; no React or DOM.
- `ui/src/actions/contextHeader.ts` — compact active-context header builder and serializer with
  id/character caps.
- `ui/src/actions/bus.ts` — dispatcher with outcome objects; `dispatch` never throws, `dispatchAll`
  stops at the first non-done outcome.
- `ui/src/actions/ActionBusProvider.tsx` — React context carrying the bus and the current header.
- `ui/src/actions/index.ts` — public exports.
- `ui/scripts/test-lib.mjs` — bundles the pure modules and tests validation, safety and the header.
- `ui/src/App.tsx` — builds the handler map from existing callbacks, keeps it in a ref so the bus
  identity stays stable, and provides the bus + header to the shell.
- `ui/src/terminal/Terminal.tsx` — item 2 added `pendingCommand?: {seq, command} | null`; item 3
  removed it when `terminal.run` moved to the agent PTY verbs in `ui/src/terminal/agent.ts`.
- `scripts/check-culture.sh` — maps `ui/src/actions` to the `action-bus` pack.

## Phases

1. **Red** — add failing tests for one valid envelope per verb, unknown verb/action, missing arg,
   wrong enum, destructive confirmation, handler failure, dispatchAll stop, and header caps.
2. **Green** — write `types.ts`, `contextHeader.ts`, `bus.ts` until those tests pass.
3. **Refactor** — share the catalog by validation/summary; keep one resolver.
4. **Red** — add a test that a preview names the object and the generateCode default is dry-run.
5. **Green** — provider and App handler map; terminal pending command.
6. **Refactor** — keep the App handler map in `useRef` so `dispatch` is stable.

## Handler contract

The bus never invents a write path:

| Action | Existing call |
|---|---|
| upsertSchema | `createSchema` / `updateSchema` + `buildSchemaPayload` |
| deleteSchema | `deleteSchema` then `handleSchemaDeleted` |
| upsertDraft | `createDraft` / `updateDraft` + `buildDraftPayload` |
| deleteDraft | `deleteDraft` then `handleDraftDeleted` |
| wireEdge | `addDraftEdge` |
| checkBlueprint | `fetchBlueprintCheck` |
| applyFix | `applyBlueprintPatch` |
| generateCode | `generateCode` (dry-run default) |
| scanProject | `openWorkspace(path)` or `refreshWorkspace` |
| invokeFn | `invokeFunction` |
| terminal.run | create/poll an agent PTY through `ui/src/terminal/agent.ts` (item 3; the earlier `pendingCommand` Cards queue was removed) |

## Decisions

- **Stable bus identity.** The handlers are replaced every render inside a ref; the dispatcher is
  created once. A consumer can hold `dispatch` without re-subscribing.
- **No id invention.** A schema/draft with no id goes through create; an id present in the loaded
  list goes through update. The server owns every generated id.
- **Focus is honest.** `focusBlock` selects the block and switches to the view that can show it; it
  does not claim to zoom or pan.
- **Terminal runs through the panel.** Browser lanes still show the existing "desktop only" notice;
  the action does not lie about executing there.

## Tests

`npm --prefix ui test` includes the new action suite. `node ui/scripts/check-ui.mjs` enforces the
source contract. No Rust change in this item.
