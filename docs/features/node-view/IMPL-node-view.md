# IMPL — Node view and explicit IDs

**Status:** implemented on `feature/node-view`; additive to `0.10.0`.

## Model

`crates/fnscope-model/src/lib.rs`

- `Parameter.inputId` (`inputId`, default empty).
- `Step.inputIds` (`inputIds`, default empty).
- `FnRecord::global_step_id(step_id)` returns `fnId:stepId`.
- `InvokeResponse.fnId` (`fnId`, optional).
- `TraceEntry.fnId` / `stepId` / `inputIds` (`fnId`, `stepId`, `inputIds`; all optional/defaulted).

All additions are optional so old manifests, cached graphs and stored rows still load.

## Scanner

`crates/fnscope-core/src/scan.rs`

- `assign_stable_ids(fn_id, parameters, steps)` runs after each adapter returns.
- Input ids use `fnId:input:<name>`, with an index suffix on duplicate names.
- Empty step ids become `step-N` (existing behaviour kept).
- `step.inputIds` maps each `step.inputs` text to a declared parameter by its root name, so
  `input.sentence` links to the `input` parameter; unknown expressions such as `Math.min` are
  ignored.

## Store

`crates/fnscope-store/src/lib.rs`

- Schema v3 adds `parameters.input_id` and `steps.input_ids_json`.
- `migrate()` adds each missing ID column in place; project history is never dropped.
- Inserts and selects carry the new fields.
- The migration/round-trip tests assert class name, input id and step input links.

## Server

`crates/fnscope-server/src/lib.rs`

- `simulate()` sets `InvokeResponse.fnId` and fills each `TraceEntry` with `fnId`, global
  `stepId` and `inputIds`.
- `invoke_result()` sets the top-level fnId for live responses and fills `fnId` on runner trace
  entries that are not manifest steps (stdout, exception).
- The trace map key remains the per-function step id for compatibility with the existing UI.

## UI

`ui/src/lib/types.ts`

- `ViewId` and `VIEW_IDS` gain `node`; `Parameter.inputId`, `Step.inputIds`,
  `TraceEntry.fnId/stepId/inputIds` and `InvokeResponse.fnId` are optional.

`ui/src/lib/nodeView.ts`

- Builds the resolved edge set once from `callsFnId`.
- Forward BFS follows outgoing edges; backward follows the same edges reversed.
- Caps at 30 functions and 4 hops, reports truncation, returns layers by depth.
- `globalStepId()` and `inputIdsFor()` are shared helpers.

`ui/src/views/NodeView.tsx`

- Sharp rectangular cards (`rounded-none`), one per reachable function.
- Cards show function name, fnId, input chips and step ids/titles.
- SVG cubic edges carry an arrow marker and the calling step id.
- Forward lays columns left-to-right from the anchor; backward reverses the columns.
- The Direction toggle is a two-button group, not a pill.
- Selected and active cards are outlined; active input chips and the active step are accented.
- The active outgoing edge is emphasised with the run's `fnId`/`stepId`.
- Truncation and empty directions are stated.

`ui/src/components/ViewSwitcher.tsx`, `ui/src/lib/shortcuts.ts`, `ui/src/views/index.tsx`

- Node is view 5 (`Network` icon); existing shortcuts 1–4 are unchanged.

## Refinement (2026-12-07)

- `NodeView` root is `h-full min-h-0 flex flex-col`; the canvas viewport is `flex-1` and
  `overflow-hidden`, so it uses the available viewport height instead of the content height.
- `CanvasTransform { zoom, x, y }` and pure `clampZoom`, `zoomAtPoint`, `fitCanvas` helpers live
  in `lib/nodeView.ts`. Wheel zoom is anchored at the cursor; controls zoom around the viewport
  centre; Fit recentres the world. Zoom range is 35%–250%.
- Pointer drag pans only when the press starts on empty canvas; cards and controls are excluded.
  Two-finger touch pinch zooms around the touch midpoint.
- Cards are compact (`212×68`): name, FN/CTOR/CLASS badge, input count and step count. Details
  move to a hover/focus popover (fnId, description, all inputs, all steps). The popover stays
  open when the pointer moves into it, is focusable, scrolls internally and does not forward
  wheel events to the canvas zoom. `placePopover` searches a small ring around the hovered card,
  prefers the nearest zero-overlap slot, and only falls back to the least-overlapping near slot
  when every ring position is covered. It never chooses a distant viewport corner.
- `isLeafFunction` drives double-click Story: a block with no resolved outgoing call opens Story.
- Every card has a Story button wired to `onOpenStory`; `App` selects the function and sets the
  Story view. The Node view does not drill down on a single click; it only selects.
- Tests cover fit/zoom math, leaf detection and kind labels.

## Limits

- Step-level stream events are not available from the current harnesses; highlighting uses the
  real returned trace.
- The Node view has no pan/zoom or saved layout; the cap keeps the canvas bounded.
- Backward traversal uses the same resolved call edges; unresolvable external callers remain in
  the 1-Hop list but cannot become blocks.
