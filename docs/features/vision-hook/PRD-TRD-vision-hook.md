# PRD-TRD — vision-gated viewport capture (item 3)

## Goal

Let a vision-capable model answer layout and spatial questions from one compact screenshot, while
text-only models never receive an image payload.

## Behaviour

- `/api/ai/settings` reports `vision: true` only for a recognized vision model family.
- The assistant request may carry `image`, a png/jpeg/webp data URL under 2 MB.
- A request with an image against a non-vision model returns `400` before the backend runs.
- A text-only request keeps the existing string `content` message shape exactly.
- An image request uses the OpenAI content-part array: text then `image_url`.
- The panel shows a camera toggle only when `vision` is true. It also captures automatically when
  the question matches the visual-intent words (`look`, `layout`, `clipped`, `overlap`, `spacing`,
  `screenshot`, `viewport`, `visual`, `misaligned`, `cut off`).
- The image is captured at the moment of sending, attached to that request only, and shown as a
  "Viewport attached" chip under the user turn.
- `ui.captureViewport` is a catalog action; its handler returns `{data, target, width, height}`.

## Non-goals

- No image storage, history replay or server-side cache.
- No full-page or multi-frame capture.
- No vision check by calling the provider; capability is a model-name allowlist.
- No voice (item 4).

## Acceptance

1. `is_vision_model` is true for gpt-4o/4.1/5, Claude 3/4, Gemini, llava, Qwen-VL, DeepSeek-VL,
   GLM-4V, Pixtral, InternVL and MiniCPM-V; false for text-only and empty names.
2. A text-only model with an image gets `400` and the backend is not called.
3. A vision model receives the validated image exactly once.
4. Text turns serialize `content` as a string; image turns serialize a two-part array.
5. A non-data URL, gif, or >2 MB payload is rejected.
6. The UI gate returns false for text-only even if the camera is requested, and false for a
   non-visual question without the camera.
7. `ui.captureViewport` validates `canvas|drawer|auto`; the handler returns a JPEG data URL.
8. UI and Rust suites pass with `UI_CHECK_OK`, a fresh build and `CULTURE_OK`.

## Evidence

`docs/features/vision-hook/VERIFY-vision-hook.md`.
