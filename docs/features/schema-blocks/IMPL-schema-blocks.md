# IMPL: Visual Schema Blocks & Wiring

**Slug:** schema-blocks
**Status:** Complete
**Date:** 2026-12-08

## Phase Plan

One UI pack over the accepted Feature 2 routes. No Rust change is expected; if the
browser reveals a missing server field, stop and log drift before editing Rust.

### Phase 1: Types, API client and helpers — Complete 2026-12-09

**Build:**
- `ui/src/lib/types.ts`: `SchemaRecord`, `SchemaField`, `SchemaRelation`.
- `ui/src/api.ts`: `fetchSchemas`, `createSchema`, `updateSchema`, `deleteSchema`;
  `ApiError.body` carries the parsed error JSON, including `referrers`.
- `ui/src/lib/schema.ts`: `normalizeSchemaRecord`, `emptySchemaDraft`,
  `draftFromSchema`, `buildSchemaPayload`, constraint parsing, referrer formatting,
  `layoutSchemaBlocks`, `schemaFieldPreview`.
- Register the helper tests in `ui/scripts/test-lib.mjs`.

**Verify:**
- [ ] `npm --prefix ui test` covers normalization, id preservation and referrers
- [ ] a draft with existing ids builds a payload that sends them unchanged

**Blocked by:** nothing.

### Phase 2: App state, status and schema-only readiness — Complete 2026-12-09

**Build:**
- `ui/src/App.tsx`: `schemas`, `schemaLoad`, `schemaSelectedId`, `schemaEditor`;
  fetch on scope change, poll every 3 s, abort on scope change, pause while the
  inspector is open, keep the last good list on a transient error.
- Status becomes ready when functions **or** schemas exist; schema-only scope
  selects Node once; selecting a removed schema clears its state.
- `ui/src/explorer/Explorer.tsx`: `+ Add Schema` action when a scope exists.
- `ui/src/components/AppShell.tsx`: no change unless the drawer needs a schema mode.

**Verify:**
- [ ] schema-only scope shows the Node canvas, not the empty-project state
- [ ] `npm --prefix ui test` still passes; `bash ui/build.sh` builds

**Blocked by:** Phase 1.

### Phase 3: Schema region on the Node canvas — Complete 2026-12-09

**Build:**
- New `ui/src/views/schema/SchemaLayer.tsx` (cards, SVG wires, drag ghost, relation
  popover, selection) fed by `layoutSchemaBlocks`.
- `ui/src/views/NodeView.tsx`: optional `fn`, schema region above function
  reachability, combined bounds and Fit, shared transform, no re-fit on a poll.
- `ui/src/views/props.ts` and `ui/src/views/index.tsx`: schema props and the
  no-function branch.
- `ui/src/App.tsx`: render `CanvasViews` when functions or schemas exist.

**Verify:**
- [ ] a schema-only project renders cards and a labelled wire
- [ ] mixed mode renders schemas above functions; both Fit together
- [ ] `node ui/scripts/check-ui.mjs --source` passes on the new files

**Blocked by:** Phase 2.

### Phase 4: Schema Inspector — Complete 2026-12-09

**Build:**
- New `ui/src/schemas/SchemaInspector.tsx` in the drawer: name, description, ordered
  fields, type datalist, required, reorder, remove, constraints (unique, min, max,
  default, custom), Save and Delete.
- Create calls `POST`; edit calls `PUT` with every existing id; success refreshes and
  selects the saved schema.
- Delete asks inline; a `409` renders `Schema (relationIds)` and keeps the draft.
- App closes the invoke drawer when the schema inspector opens, and vice versa.

**Verify:**
- [ ] create in an empty scope shows the new block and server ids
- [ ] edit/rename/reorder/constraint save keeps every id on reload
- [ ] delete `User` while `Wallet` points at it shows the 409 list and keeps state

**Blocked by:** Phase 3.

### Phase 5: Relation wiring and live sync — Complete 2026-12-09

**Build:**
- Complete the drag handle → popover → source-schema `PUT` path.
- Click a wire to edit kind/label or remove it by `relationId`.
- Keep transform/selection across a poll; refresh immediately after save/delete.
- Handle an externally removed selected schema by closing the inspector cleanly.

**Verify:**
- [ ] drag `Wallet → User`, save, see the labelled wire and the stored relation
- [ ] edit the wire, then remove it; both survive a reload
- [ ] a CLI schema create appears on the open canvas without a reload
- [ ] a CLI update preserves zoom/pan/selection

**Blocked by:** Phase 4.

### Phase 5b: Spatial canvas and smart wiring — Complete 2026-12-09

**Build:**
- `ui/src/state/uiState.ts`: `schemaPositions` per scope, normalized and persisted.
- `layoutSchemaBlocks(schemas, saved)` claims free grid cells for new blocks and
  honours saved coordinates; a card drag moves the selected set and writes positions
  on pointer-up.
- `SchemaLayer`: outbound/inbound ports, selected-wire endpoint handles, target
  re-route, empty-space/Delete removal, live target verdicts and reason badge.
- `lib/schema.ts`: `checkConnection` (duplicate invalid; self/inverse/missing id
  warnings).
- App: optimistic relation writes with previous-schema rollback and the exact server
  error.

**Verify:**
- [ ] a dragged block keeps its position after reload; other blocks do not move
- [ ] a new external schema appears in a free cell, never on a placed block
- [ ] duplicate kind is red and refused; self/inverse/no-id are amber and allowed
- [ ] re-routing a wire or dropping it on empty space updates/removes only that relation
- [ ] a forced 400/409 restores the previous wire and shows the server message
- [ ] Shift+Click selects multiple blocks and a drag moves the set

**Blocked by:** Phase 5.

### Phase 6: Simulation, browser audit, drift and full gate — Complete 2026-12-09

**Build:**
- `docs/features/schema-blocks/simulate.sh`: temporary database, CLI seeding, real
  server, route/asset assertions, cleanup.
- `docs/features/schema-blocks/VERIFY-schema-blocks.md`: scenario evidence.
- Archive or remove `simulate-pre.html` after reconciliation, update README/STATUS if
  the UI adds visible commands or terms, and run the drift review sub-agent.

**Verify:**
- [ ] `cargo fmt --all -- --check`
- [ ] `FNSCOPE_PYTHON=/usr/bin/python3 cargo test --workspace`
- [ ] `npm --prefix ui test`
- [ ] `bash ui/build.sh` then `node ui/scripts/check-ui.mjs`
- [ ] `bash scripts/check-culture.sh`
- [ ] `bash docs/features/schema-blocks/simulate.sh`
- [ ] browser audit covers the eight cases in the Simulation Contract

**Blocked by:** Phase 5.

### Phase 7: Constraint pills and spatial block interactions — Complete 2026-12-09

**Build:**
- Replace the flat constraint inputs with active-rule pills and a `+ Rule` menu
  (`unique`, `min`, `max`, `default`, `pattern`, `enum`, Custom); enum/Custom values
  use the existing JSON explorer and the stored JSON map is unchanged.
- Single-click selects a Schema Block and its wires; double-click opens the inspector.
- Add a bottom-right resize handle and persist `{width,height}` per scope/schema in
  `UiState.schemaSizes`; compact cards hide the field list.
- Add a collision-aware, scrollable hover popover with every field, type, required
  flag and constraint.

**Verify:**
- [ ] `npm --prefix ui test` covers pill labels, preset parsing, size clamping and
  position/size normalization
- [ ] browser: add/remove preset + custom rules, save/reload
- [ ] browser: single-click select, double-click drawer, resize/minimize persistence
- [ ] browser: hover popover stays inside the viewport and scrolls
- [ ] `node ui/scripts/check-ui.mjs`

**Blocked by:** Phase 6.

## Phase Dependencies

`1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 7`. The canvas needs the schema state; the inspector and
wiring need the canvas selection and the API client; the final sim needs the built UI.

## Test Strategy

Pure helpers live in `ui/src/lib/schema.ts` and are bundled by
`ui/scripts/test-lib.mjs` with esbuild, like the existing lib tests. Component logic
is proven in the real browser against a temporary database: create/edit/wire/delete/
live-sync, with screenshots and no console errors. Rust is unchanged but the full
suite still runs as the final gate. The post-impl script proves routes, seeded data,
served assets and cleanup; the browser proves interaction.

## Dependency Analysis (opensrc)

No new dependency. React, lucide-react, the existing drawer, pointer events and SVG
are enough. Tailwind classes already cover the card, badge and form styles.

## Rollout

Additive UI only. `ui/dist` is rebuilt and embedded by the server. No store migration,
API change or release. Old servers without schema routes render the existing UI with
no schema actions.

## Risk Notes

- **NodeView size:** it is already 651 lines. Put schema cards, wires and the popover
  in `SchemaLayer`; keep NodeView as layout and framing.
- **Pan vs drag:** the card handle must stop propagation or the canvas pan starts.
- **Stable ids:** every save sends back existing ids; do not key React lists by index
  where a removed field would shift ids.
- **409 body:** `ApiError` must keep the parsed body; a bare status message loses the
  referrers and the requirement.
- **Poll races:** abort on scope change; skip while the inspector is open; never
  replace the last good list on a transient error.
- **No re-fit:** a poll must not call Fit; the existing `userAdjusted` guard is the
  model.
- **Drawer exclusivity:** schema inspector and invoke drawer share the slot; open one
  only by closing the other.
- **Compatibility mode:** no schema request error and no Add Schema action.
- **Windows/WSL:** run UI scripts through WSL; rebuild `ui/dist` before check-ui.
