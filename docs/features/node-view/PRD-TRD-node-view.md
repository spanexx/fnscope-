# PRD-TRD — Node view and explicit IDs

**Status:** implemented on `feature/node-view`; additive to `0.10.0`.

## Problem

The graph carried a function id and a per-function step id, but inputs had no id and the invoke
response did not name the function that owned each trace entry. The UI could not reliably connect
a live run to the exact block, step and input, and there was no reachability view that showed how
calls flow from the selected function.

## Requirements

1. Add `Parameter.inputId` and `Step.inputIds` as optional, defaulted manifest fields.
2. Fill input ids during scanning; keep step ids unchanged and pair them with fnId in traces.
3. Add `InvokeResponse.fnId` and `TraceEntry.fnId` / `stepId` / `inputIds`.
4. Preserve old manifests and the store schema through in-place column migrations.
5. Add a `node` canvas with sharp rectangular blocks and directed SVG edges.
6. Anchor on the selected function; default to forward reachability; provide a backward toggle.
7. Bound the canvas to 4 hops and 30 functions and state truncation.
8. Highlight the active block, step and outgoing edge during the real trace replay.
9. Keep Story, 1-Hop, Split and Raw unchanged; add Node as view 5.
10. Cover model, scanner, server, store and UI reachability with tests.

## Schema additions

```text
Parameter.inputId: string        // optional, default ""
Step.inputIds: string[]          // optional, default []
InvokeResponse.fnId: string?     // optional
TraceEntry.fnId: string?         // optional
TraceEntry.stepId: string?       // optional, global fnId:stepId
TraceEntry.inputIds: string[]    // optional, default []
```

The trace map key stays the per-function step id. `(fnId, stepId)` is the global identity.

## Node view

- Blocks: `rounded-none` cards, name + fnId + input chips + step ids.
- Edges: SVG cubic paths with an arrow marker and the calling step id.
- Forward: BFS over `callsFnId`; backward: the same edges reversed.
- Layout: one column per BFS depth; backward reverses the columns so callers sit left of the
  anchor.
- Active run: `run.fnId` + `run.stepIds[run.stepIndex]` highlight the card, step and edge.
- Empty and truncated states are explicit.

## Non-goals

- Per-step streaming events from inside the target process.
- Live graph editing or persisted node positions.
- A whole-project graph.
- Changing the existing four views or their shortcuts.
