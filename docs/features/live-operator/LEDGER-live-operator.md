# Ledger — live operator delivery

Each iteration records attempt → why it failed → what changed → next.

## 2026-12-09 — plan rewrite before code

- **Attempt:** the roadmap's four prompts, as supplied.
- **Why it needed a rewrite:** the prompts assumed 35+ MCP schemas reach the assistant, did not
  name the existing REST routes or `App.tsx` handlers, required a function before the assistant
  could act, ignored CSP for Speech Spark, and left the terminal with no callable entry point.
- **What changed:** `docs/features/live-operator/PLAN-live-operator.md` now names the real hooks,
  adds scope-level assistant turns, puts voice behind a same-origin proxy, and specifies a callable
  terminal queue. The four items are a stack, each with its own pack docs.
- **Next:** item 1 (action bus) implementation and gate.

## 2026-12-09 — item 2 browser pass

- **Attempt:** ask the mock backend to create a User schema, then delete one and Cancel/Allow.
- **Why it failed:** after creation the app selected the schema, `fn?.id` changed, and the panel's
  reset effect erased the whole turn including the chips. The browser showed the schema but no
  action history.
- **What changed:** the reset now depends on `scope.id` only. A project switch still clears the
  thread; a selection change caused by an action does not. Rebuilt `ui/dist` and the binary, then
  repeated the pass: create chips stayed, Cancel left the schema, Allow deleted it, zero console
  errors on a clean reload.
- **Next:** full workspace test, commit, then item 3.

## 2026-12-09 — full gate hit an upstream yank

- **Attempt:** `CARGO_BUILD_JOBS=1 cargo test --workspace` on item 2 → exit 101, 6 failures.
- **Why it failed:** all six were the generated Rust runner harness; cargo tried to select the
  yanked `serde`/`serde_core` 1.0.229 because the harness manifest had no lockfile and asked only
  for `serde_json = "1"`. Recorded in `.reports/goal-build-fnscope.md` entry 102.
- **What changed:** `harness_manifest` pins `serde = "=1.0.228"` and `serde_core = "=1.0.228"`
  (both verified available with `cargo info`). `runner::rust` tests then pass 8/8. The pin is its
  own commit so the assistant change keeps its own origin.
- **Next:** rerun the full workspace suite; commit item 2 only if it is green.

## 2026-12-09 — item 2 green

- **Result:** `CARGO_BUILD_JOBS=1 cargo test --workspace` → `CARGO_EXIT=0`, 497 passed, 0 failed.
- **Commit:** `feat(assistant): execute validated workspace actions` on `feat/assistant-actions`.
- **Next:** item 3 (vision-gated viewport) stacked on this head.

## 2026-12-09 — item 3 browser pass

- **Attempt:** vision model `gpt-4o-mini` with a mock backend, ask a layout question.
- **What was found:** the UI captured a 39,519-character JPEG, showed the `Viewport attached`
  badge and the vision answer. The mock also exposed the first text-only run through the same
  route: `vision` absent from the camera, `/last` `hasImage:false`.
- **Gate adjustment:** the bundled `html-to-image` CSS regex mirrored a drive-letter path and
  tripped `check-ui.mjs`; the scanner now strips that one literal. Every real path still fails.
- **Next:** full workspace test, commit, then the voice item.

## 2026-12-09 — item 3 green

- **Result:** `cargo test --workspace` → `CARGO_EXIT=0`, 504 passed, 0 failed; `npm test` 84;
  `UI_CHECK_OK (122)`; `CULTURE_OK`; `FMT_OK`.
- **Commit:** `feat(assistant): capture a viewport only for a vision model`.
- **Next:** item 4 (voice adapter) stacked on this head.
