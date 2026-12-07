# VERIFY — Node view and explicit IDs

**Status:** implemented on `feature/node-view`; browser-checked on the rebuilt server.

## Model, scanner, store

| Check | Command | Result |
| --- | --- | --- |
| Model serialization | `cargo test -p fnscope-model` | camelCase `fnId`/`stepId`/`inputIds` round-trip |
| Scanner IDs | `cargo test -p fnscope-core` | `stable_ids_link_parameters_and_step_inputs` passes |
| Store round-trip | `cargo test -p fnscope-store` | 4 passed; input id and step links survive |
| Schema migration | `cargo test -p fnscope-store` | schema-1 store gains class/input/step-ID columns in place |

Observed graph values for `grade-sentence-exercise`:

```text
inputId      grade-sentence-exercise:input:input
stepInputIds grade-sentence-exercise:input:input
stepId       step-1
fnId         grade-sentence-exercise
```

## Server

- `cargo test -p fnscope-server` -> 102 passed.
- `simulate_invocation_builds_a_trace` asserts:
  - `InvokeResponse.fnId == "echo-fn"`;
  - `trace["step-1"].fnId == "echo-fn"`;
  - `trace["step-1"].stepId == "echo-fn:step-1"`;
  - `trace["step-1"].inputIds[0] == "echo-fn:input:x"`.

## UI

- `npm --prefix ui test` -> **14 passed**, including:
  - `node view walks forward and backward from the anchor only`;
  - `JSON explorer writes, renames and deletes without mutating the input`;
  - `JSON explorer scalar parsing keeps null, booleans, numbers and text distinct`.
- `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK (69 source files, source only)`.
- `bash scripts/test-all.sh` -> `ALL_TESTS_OK`; `cargo test --workspace` -> 370 passed
  (server 102, store 4); `CULTURE_OK`; `WORKSPACE_SIM_OK`.

## Browser evidence

Rebuilt release server on `http://127.0.0.1:4312` with `tests/fixtures/sample_app`.

- Node view on `grade-sentence-exercise`:
  - 5 blocks: `grade-sentence-exercise`, `evaluate-grammar-role`, `dispatch-webhook-event`,
    `tokenize`, `infer-syntactic-job`.
  - 4 edges with step labels `step-1`, `step-6`, `step-1`, `step-3`.
  - Card input ids include `grade-sentence-exercise:input:input`,
    `evaluate-grammar-role:input:input`, `tokenize:input:sentence`.
- Backward direction on `grade-sentence-exercise`: 1 block, 0 edges (no resolved callers).
- Live replay: with the run revealing `step-1`, the card's `step-1` row was accented and the
  matching SVG edge had `stroke-width="2.5"` and `text-accent`; the other edges stayed
  `1.4`/`text-line-strong`.
- Invoke drawer Arguments now renders the row explorer: breadcrumb `arguments`, editable key
  `input`, value cell with `null` placeholder. The previous text preview is replaced.

## Refinement (2026-12-07)

- The canvas is a full-height flex surface (`data-node-canvas`), not a content-sized box. In a
  1289×886 browser viewport the measured canvas was 963×695.
- Wheel zoom is anchored under the cursor; the controls cover zoom out/in, live percentage and
  fit. Browser check: wheel moved 72% to 113%, Fit returned to 72%.
- Drag-pan starts on empty canvas space; cards and the zoom controls do not start a drag.
- Cards are compact 212×68 blocks: name, FN/CTOR/CLASS badge, input count and step count.
- Hover/focus opens a 324×260 detail popover with the full name, fnId, description, all inputs
  and all steps. The pointer can move into it and it stays open; it is keyboard-focusable,
  `overflow-y-auto`, and scrolling it does not zoom the canvas. Placement is constrained to a
  small ring around its own card: the nearest zero-overlap slot wins, and only a fully blocked
  near ring falls back to the least-overlapping near slot. It never jumps to a viewport corner.
  Browser check over all five cards: zero overlaps and gaps of **3–69px** from the hovered card
  (previously the panel could land far across the canvas). Focus stayed on the popover and wheel
  inside it left zoom at 100%.
- Every card has a Story button. Browser click opened `gradeSentenceExercise` in Story.
- A downstream leaf (no `callsFnId`) opens Story on double-click. Browser check on
  `dispatch-webhook-event` (1 block, 0 edges) switched to Story.

Updated UI evidence: `npm --prefix ui test` -> **16 passed**, including the fit/zoom and
leaf/kind helpers; `UI_CHECK_OK (69 source files, source only)`.

## Limits

- Browser check used the sample graph and simulate mode; live Python/Node/Go/Rust traces carry
  the same IDs but were not re-run for every language in this pass.
- No independent reviewer subagent was available in this session; the gate is the orchestrator's
  own run. Recorded as a review limit, not as an independent PASS.
