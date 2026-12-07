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

## Limits

- Step-level stream events are not available from the current harnesses; highlighting uses the
  real returned trace.
- The Node view has no pan/zoom or saved layout; the cap keeps the canvas bounded.
- Backward traversal uses the same resolved call edges; unresolvable external callers remain in
  the 1-Hop list but cannot become blocks.
