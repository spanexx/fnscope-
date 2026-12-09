# VERIFY — pluggable voice adapter (item 4)

## Commands and real output

- `npm --prefix ui test` → `# tests 86`, `# pass 86`, `# fail 0`.
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (127 source files)`.
- `bash ui/build.sh` → `dist/app.js 767948`, `dist/app.css 47806`.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `cargo test -p fnscope-server --lib voice` → `6 passed; 0 failed`.
- `CARGO_BUILD_JOBS=1 cargo test --workspace` → `CARGO_EXIT=0`, **511 passed, 0 failed**.

## Proxy evidence (mock Speech Spark on `:4598`)

- `GET /api/voice/status` → `{"available":true,"provider":"speechspark","tts":true,"stt":true}`.
- `POST /api/voice/tts` with "Hello from fnscope" → HTTP 200, 52 bytes, header `RIFF`.
- `POST /api/voice/stt?sessionId=test-1&sequence=0` with a raw WAV body →
  `{"sequence":0,"text":"wire the checkout draft to User"}`.
- Mock `/last` after the UI auto-speak → `{"route":"tts","bytes":0,"textLength":21}`.

## Browser facts

Provider present:
- Mic `[aria-label="Start voice input"]` and speaker `[aria-label="Auto-speak replies"]` render.
- The speaker toggle set `aria-pressed="true"`.
- Asking "Switch to the map view" produced one `done` action chip and the auto-speak call reached
  the TTS proxy (mock `/last` route `tts`, 21 characters).
- Zero console errors.

Provider absent (`FNSCOPE_SPEECHSPARK_URL=http://127.0.0.1:9`):
- `/api/voice/status` → `available:false`, `tts:false`, `stt:false`.
- Neither the mic nor the speaker renders; there is no alert.
- Zero console errors.

## Limitation stated honestly

Browser automation cannot grant microphone permission, so the live MediaRecorder capture is not
clicked in this pass. The recording path is covered by the pure `encodeWav` test and the server
proxy's WAV-to-transcript curl call. The UI control, availability gate, TTS round trip and the
hidden state are verified in the browser.

## Deviation recorded

The first implementation kept a browser `SpeechRecognition` fallback. Chromium exposed it, so the
mic stayed visible with Speech Spark offline, contradicting the roadmap. The fallback was removed;
`chooseVoiceProvider` now returns Speech Spark only when TTS and STT both answer, otherwise null.
Recorded in the GRILL, IMPL decision and the ledger.

## Files

`crates/fnscope-server/src/{voice,lib}.rs`, `docs/contract/rust-api.md` §25,
`ui/src/voice/{types,wav,speechspark,registry,index}.ts`,
`ui/src/assistant/AssistantPanel.tsx`, `ui/scripts/test-lib.mjs`, `ui/dist/*`,
`scripts/check-culture.sh`.
