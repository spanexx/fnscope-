# IMPL — vision-gated viewport capture (item 3)

## Server

- `crates/fnscope-server/src/ai_settings.rs`
  - `is_vision_model(model)` with a conservative marker allowlist; unknown/empty is false.
  - `AiSettingsView.vision` so the browser sees the same decision.
  - Test: `vision_is_a_conservative_model_capability`.
- `crates/fnscope-server/src/assistant.rs`
  - `AssistantRequest.image: Option<String>`.
  - `MAX_IMAGE_CHARS = 2_800_000` (about 2 MB decoded).
  - `validate_image_data_url` accepts only png/jpeg/webp data URLs and enforces the cap.
  - `build_messages` keeps string content for text turns and emits
    `[{type:"text"},{type:"image_url"}]` when an image is present.
  - `AssistantBackend::answer` gains `image: Option<&str>`; the system prompt names the viewport.
  - Tests: message shapes, data-URL validation, prompt mention.
- `crates/fnscope-server/src/lib.rs`
  - `answer_in_scope` reads the model and vision flag under the AI lock, rejects an image for a
    text model with `400`, validates the data URL, and passes the owned image into the blocking
    answer task.
  - `ai_test` passes `None`.
  - Tests: text-only request is `400` and the backend records no call; a vision model receives the
    exact image once.
- Allowlist and system prompt add `ui.captureViewport`.

## UI

- `ui/src/vision/gate.ts` — pure `shouldAttachViewport` and visual-intent regex.
- `ui/src/vision/capture.ts` — resolves canvas/drawer, `toJpeg` at max 1024 px and quality 0.62,
  returns `{data,target,width,height}`.
- `ui/src/actions/types.ts` — `ui.captureViewport {target?: canvas|drawer|auto}`.
- `ui/src/App.tsx` — handler returns the capture result in the outcome `data`.
- `ui/src/lib/types.ts` — `AssistantRequest.image`, `AiSettings.vision`.
- `ui/src/assistant/AssistantPanel.tsx` — fetches settings, shows the camera only for vision,
  captures on demand or on visual-intent words, attaches the image to one request, renders the
  "Viewport attached" chip.
- `ui/package.json` / `package-lock.json` — `html-to-image` 1.11.13 (MIT).
- `ui/scripts/check-ui.mjs` — ignores the bundled CSS parser regex `src:\s*` when scanning dist;
  every real drive path is still rejected.
- `ui/scripts/test-lib.mjs` — gate matrix and catalog test.

## Decisions

- **Conservative capability.** Unknown model names never get images.
- **One-turn attachment.** The image is not repeated in history; the next request starts clean.
- **Drawer wins.** `auto` captures the open drawer because that is where the user is looking;
  otherwise the canvas.
- **Preview the gate.** The user-turn chip says the viewport was attached, so a surprising answer
  is explainable.

## Gate

The six commands used by item 2, plus a browser pass with a mock vision model.
