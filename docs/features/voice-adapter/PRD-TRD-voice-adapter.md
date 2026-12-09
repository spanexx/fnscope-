# PRD-TRD — pluggable voice adapter (item 4)

## Goal

Add optional two-way voice to the assistant without making Speech Spark, the browser, or a missing
provider able to break text chat.

## Behaviour

- `GET /api/voice/status` reports `{available, provider, tts, stt}` from a bounded Speech Spark
  health probe; any failure is `available:false` and never an error page.
- `POST /api/voice/tts` accepts `{text, voiceId?}`, trims text, caps it at 600 characters, and
  returns the provider WAV bytes.
- `POST /api/voice/stt?sessionId&sequence` accepts raw `audio/wav`, caps the body at 512 KiB, and
  returns the provider transcript JSON.
- The UI plugin contract is `isAvailable / startListening / stopListening / speak`.
- Speech Spark wins when TTS and STT both answer; otherwise `null` and no mic. External OS dictation
  and text chat remain the documented fallback.
- Dictation records one window, converts it to WAV, posts it, and appends the transcript to the
  composer.
- Auto-speak is a session toggle; it reads the first 240 characters of an answer.
- No error from voice disables text chat. A failed speak turns auto-speak off.

## Non-goals

- No streaming partial transcripts.
- No provider selection dialog or stored voice preference.
- No cloud voice keys in the browser.
- No audio history or attachment to the model.

## Acceptance

1. URL composition has no double slash for health/TTS/STT.
2. TTS text is trimmed; empty and >600 chars are rejected.
3. Audio empty / >512 KiB is rejected before the provider call.
4. Session ids reject spaces, `&`, empty and >64 chars.
5. Status is unavailable when nothing listens and carries no token.
6. `chooseVoiceProvider` returns Speech Spark only when available+tts+stt, otherwise null.
7. `encodeWav` writes RIFF/WAVE, mono, 16-bit, the right sample rate and little-endian samples.
8. With the provider absent the panel renders no mic and logs nothing.
9. With the provider present the mic renders; the server proxies WAV and a transcript.
10. All six gates pass.

## Evidence

`docs/features/voice-adapter/VERIFY-voice-adapter.md`.
