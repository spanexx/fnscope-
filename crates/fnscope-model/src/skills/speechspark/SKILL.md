---
name: speechspark
description: SpeechSpark capabilities, CLI commands, TTS/STT agent usage.
version: 1.0.0
author: spanexx
license: MIT
metadata:
  hermes:
    tags: [speechspark, tts, stt, dictation]
    related_skills: [say]

---

# SpeechSpark — Full Capabilities

## When to Use

Load this skill when the task involves SpeechSpark in any way: asking what
it can do, choosing a CLI command or REST endpoint for TTS/STT/dictation,
wiring an agent to its MCP server, managing voices/engines/models, or
working inside the speechSpark repo (verify/install workflow).

One Go binary serving an Angular 21 SPA + REST API on :3847.
Binary: `~/.local/bin/speechspark` · Data: `~/.local/share/speechspark/` · Service: `speechspark.service` (user systemd).

## What it can do

1. **Text-to-Speech (TTS)** — neural speech from text via Piper (local, pluggable engines) + cloud voices. Cached (`tts-cache/`), sentence-chunked streaming to the web studio, CLI, and agents.
2. **Speech-to-Text (STT)** — local transcription of audio files or microphone (`stt-models/`, `stt-engines/`).
3. **Voice Dictation** — press-a-key, talk, transcribed text lands in your clipboard / where you type.
4. **Web Studio (SPA)** — browser UI at `http://localhost:3847`: synthesize, pick voices, play/download audio; installable as a PWA (desktop + mobile).
5. **Delivery** — forward generated/local audio straight to a chat channel: `deliver --to platform:chat_id`.
6. **MCP server** — AI agents get TTS tools over Model Context Protocol (`speechspark mcp`). Secrets/lifecycle tools are deliberately NOT exposed.
7. **Engine management** — install/list/switch/remove Piper voice engines and pull STT models from the CLI.
8. **Health & self-repair** — `doctor` checks install health; `--fix` applies safe repairs.
9. **Service mode & boot start** — headless background server (`--service`), desktop launcher, optional start-on-login.

## CLI command map

```
lifecycle:  start | stop | status | restart | open
studio:     say | voices | config | deliver --to platform:chat_id
dictation:  listen        # mic → text (clipboard)
            transcribe    # file → text (--json)
engines:    engine install|list|use|remove
            stt install|pull|status
mcp:        mcp                       # run MCP server for agents
service:    install | desktop | service setup|disable|status | doctor [--fix] | version
```

### TTS pronunciation rules

SpeechSpark uses generated neural TTS, so acronyms and short initialisms must be written with comma pauses when they are meant to be spoken letter by letter. Use `A, I` — never `AI` or `A I` — plus `C, L, I`, `S, T, T`, `M, C, P`, `W, A, V`, `F nine`, and `C, T, R, L plus U` in spoken text; do not rely on the renderer to infer pronunciation from `AI`, `CLI`, `STT`, `MCP`, `WAV`, `F9`, or `Ctrl+U`. Keep normal product names and command strings unchanged when they are being shown visually, but create a spoken-safe version for voiceover. Run a short `speechspark say` pronunciation smoke test before committing generated narration.

### Agent quick recipes

```bash
speechspark say "Build finished, tests green"      # speak out loud
speechspark say "..." --voice <name>               # specific voice
speechspark voices                                  # list voices
speechspark transcribe file.wav --json             # STT, machine-readable
speechspark deliver out.wav --to telegram:8914859465
speechspark status && speechspark doctor           # health check
```

REST endpoints are documented in the repo under `docs/api/` (`tts.md`, `lifecycle.md`, `stt.md`).

## Key facts

- Default port **3847** (`--port` overrides). Single-instance lock per port.
- Data dir override: `SPEECHSPARK_DATA_DIR` is the **BASE** dir — the app appends `/speechspark`.
- Config files in data dir: `piper.config.json` (TTS engine profiles V2), `stt.config.json`, `cli-config.json`, `speechspark.db`.
- Disk layout: `piper-voices/` (~317 MB) · `stt-models/` (~681 MB) · `tts-cache/`, `stt-cache/` (regenerable caches).
- Cloud TTS keys are server-side only; never printed or exposed through clients.

## Repo workflow (when developing it)

- Verify gate before "done": `bash scripts/verify.sh` → SHIPPABLE.
- Install globally after implementing: `bash scripts/install-global.sh` (never ad-hoc go build + cp).
- Feature packs follow GRILL → PRD-TRD → IMPL under `docs/features/<pack>/`.
- Reference docs: `usage.md` (end-user), `DEVELOPMENT.md` (build/run), `docs/api/` (endpoints).
