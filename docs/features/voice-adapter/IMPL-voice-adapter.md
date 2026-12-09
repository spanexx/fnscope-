# IMPL — pluggable voice adapter (item 4)

## Server

- `crates/fnscope-server/src/voice.rs`
  - `VoiceConfig` from `FNSCOPE_SPEECHSPARK_URL/TOKEN/VOICE`.
  - `VoiceStatus` with `available/provider/tts/stt`; `unavailable` is the quiet zero state.
  - `status()` probes `/api/health` with a 2 s timeout; any non-success/unreachable is false.
  - `synthesize()` caps text at 600 chars and returns WAV bytes.
  - `transcribe()` validates the session id and 512 KiB body, then forwards the raw audio.
  - `validate_session_id`, URL helpers and six unit tests.
- `crates/fnscope-server/src/lib.rs`
  - `mod voice;` and `GET /api/voice/status`, `POST /api/voice/tts`, `POST /api/voice/stt`.
  - All provider work runs in `spawn_blocking`; errors are one `{error}` shape with no token.
- `scripts/check-culture.sh` maps the new server file and UI folder to `voice-adapter`.

## UI

- `ui/src/voice/types.ts` — `VoicePlugin`, `VoiceStatus`, browser support.
- `ui/src/voice/wav.ts` — pure mono 16-bit PCM WAV encoder.
- `ui/src/voice/speechspark.ts` — status probe, WAV TTS playback through Web Audio, MediaRecorder
  capture decoded to WAV and posted to the proxy.
- `ui/src/voice/registry.ts` — `probeVoiceStatus`, pure `chooseVoiceProvider`, `createVoicePlugin`.
- `ui/src/assistant/AssistantPanel.tsx` — probe on open, mic and speaker controls only when a
  plugin resolves, transcript appended to the composer, opt-in auto-speak of a 240-char summary.
- `ui/scripts/test-lib.mjs` — provider matrix and WAV header/sample test.

## Decisions

- **Hidden, never broken.** No provider means no control and no console error.
- **No in-app browser fallback.** A visible mic appeared with Speech Spark offline because Chromium
  exposes `webkitSpeechRecognition`; that contradicts the roadmap. The mic is Speech Spark only;
  OS dictation and text chat are the fallback.
- **Server-side only.** CSP and the token stay untouched.
- **Batch dictation.** One stop-to-transcribe window avoids partial-transcript races; the transcript
  lands in the composer exactly where the test can read it.
- **One WAV encoder.** The pure function is the only audio-format boundary; it is unit-tested.

## Gate

The six commands from item 2, plus proxy curl evidence and a two-state browser pass.
