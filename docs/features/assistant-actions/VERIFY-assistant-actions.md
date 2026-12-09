# VERIFY — assistant operator actions (item 2)

## Commands and real output

- `npm --prefix ui test` → `# tests 82`, `# pass 82`, `# fail 0`.
  New coverage: chip hydration drops invalid envelopes, outcome/consent transitions, context-note
  JSON, spoken-summary cap.
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (119 source files)`.
- `bash ui/build.sh` → `dist/app.js 745483`, `dist/app.css 47806`.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `CARGO_BUILD_JOBS=1 cargo test --workspace` → `CARGO_EXIT=0`, **497 passed, 0 failed** across
  the workspace (the previous 490 plus 6 assistant and 1 scope-route test).

## Server tests (targeted)

`cargo test -p fnscope-server --lib assistant` → `20 passed; 0 failed`, including:
`a_valid_action_block_is_stripped_and_parsed`, `unknown_and_malformed_actions_are_dropped_without_failing_the_answer`,
`at_most_four_actions_survive`, `an_answer_without_a_block_is_untouched`,
`scope_context_counts_functions_and_files`, `assistant_allows_a_scope_level_turn_and_returns_actions`.

## Browser facts (seeded fixture, mock OpenAI-compatible backend)

- Assistant opened from the top bar; a scope-level composer ("Tell fnscope what to change…") is
  available even after the selected function is cleared.
- "Switch to the map view" rendered one chip: `done · Switched to map view · UI.SWITCHVIEW`.
- "Create a User schema with an email string field" created schema id
  `sch_18ef9946b5b16fa9001d` with `id:uuid` and `email:string`. The canvas switched to Data model
  and both chips (`Saved schema User`, `Switched to map view`) stayed in the chat. This caught and
  fixed a real defect: the old reset on `fn?.id` erased the chips when creation changed selection.
- "Delete schema …" rendered `confirmation-required` with the 409 preview and Allow/Cancel.
  Cancel set the chip to `cancelled` and the target schema still existed.
- A second delete, Allow, set the chip to `done · Deleted schema …` and the schema was gone from the
  list.
- After a clean reload with the stored project scope, a map request produced zero console errors
  and one `done` chip.

## Deviation recorded

The assistant previously reset its thread when the selected function changed. Action-caused
selection changes made that erase the chips that reported the action. The reset now follows the
project only; the next turn still sends the current `fnId` and active-context header. Recorded in
the IMPL decision and the assistant IMPL addendum.

## Files

`crates/fnscope-server/src/assistant.rs`, `crates/fnscope-server/src/lib.rs`,
`docs/contract/rust-api.md` §23, `ui/src/lib/types.ts`,
`ui/src/assistant/{AssistantPanel.tsx,actions.ts}`, `ui/scripts/test-lib.mjs`, `ui/dist/*`.
