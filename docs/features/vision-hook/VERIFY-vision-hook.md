# VERIFY — vision-gated viewport capture (item 3)

## Commands and real output

- `npm --prefix ui test` → `# tests 84`, `# pass 84`, `# fail 0`.
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (122 source files)`.
- `bash ui/build.sh` → `dist/app.js 760981`, `dist/app.css 47806`.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `CARGO_BUILD_JOBS=1 cargo test --workspace` → `CARGO_EXIT=0`, **504 passed, 0 failed**.

## Server tests

- `cargo test -p fnscope-server --lib assistant` → `24 passed; 0 failed`.
- `cargo test -p fnscope-server --lib vision` → 3 passed, including
  `vision_is_a_conservative_model_capability` and `a_vision_model_receives_the_validated_image_once`.
- `cargo test -p fnscope-server --lib text_only_model` →
  `a_text_only_model_rejects_an_image_before_the_backend_runs` passed; the mock backend recorded
  zero calls.

## Browser facts (mock OpenAI-compatible backend)

Vision model (`gpt-4o-mini`):
- `/api/ai/settings` → `"model":"gpt-4o-mini","vision":true`.
- Camera control `[aria-label="Attach viewport"]` present.
- "Look at the layout - is anything clipped or overlapping?" matched the visual gate, the user turn
  showed `Viewport attached`, and the assistant answered "I can see the viewport…".
- Mock `/last` → `hasImage:true`, `imagePrefix:data:image/jpeg;base64,/9j/4AAQS`,
  `imageLength:39519`.
- Zero console errors.

Text-only model (`text-only-model`):
- `/api/ai/settings` → `"model":"text-only-model","vision":false`.
- No camera control, no `Viewport attached` badge after the same visual question.
- Mock `/last` → `hasImage:false`, `imageLength:0`.
- Zero console errors.

## Gate adjustment

`html-to-image` bundles a CSS-parser regex whose escape begins with a drive-letter shape; the dist
path scanner read that escape as a drive letter. `ui/scripts/check-ui.mjs` now strips only that known
library regex before scanning. It still rejects every real drive path; the waiver carries the
culture marker on the exact line.

## Files

`crates/fnscope-server/src/{ai_settings,assistant,lib}.rs`, `docs/contract/rust-api.md` §24,
`ui/src/vision/{gate,capture,index}.ts`, `ui/src/actions/types.ts`, `ui/src/App.tsx`,
`ui/src/assistant/AssistantPanel.tsx`, `ui/src/lib/types.ts`, `ui/package*.json`,
`ui/scripts/{test-lib,check-ui}.mjs`, `ui/dist/*`, `scripts/check-culture.sh`.
