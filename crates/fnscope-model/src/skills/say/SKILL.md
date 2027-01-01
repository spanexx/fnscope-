---
name: say
description: Speak to Victor — explain current situation, narrate progress, deviations, and completions aloud via the speechspark client instead of dumping text in chat. Use when working with Victor on any project.
---

# IMPORTANT

Victor listens; he doesn't read long chat walls. While you implement in the.

## The command (Windows — verified 2026-09-19)

```powershell
speechspark-client.exe --speak --text 'What you are doing, in plain sentences.'
```

- Single quotes for PowerShell (double quotes get backslash-escaped into the spoken text).
- Verified: resolves voice from server catalog, plays via WASAPI on the default output. Requires the server reachable at the client config ServerURL.
- Legacy `speechspark say "..."` does NOT exist on this Windows box — do not use it.

That's it. No paplay, no ffplay, no manual audio players, ever. The client `--speak` is the only voice.


## When to speak (the loop)

- Prefer spoken updates over text chat, unless you absolutely must use text chat for code blocks or links
- Present also the text in the chat for context building.

Aim for a spoken update every ~10–15 minutes of work, or at every natural
milestone, whichever comes first. Long silence reads as "is it even working?"

## How to phrase it

Plain English first (pair with the `plain-english-first` skill): short
sentences, no jargon walls, spell out hashes and identifiers letter by letter
("D two", "S S underscore G I T"). 4–8 sentences per update is the sweet
spot — enough detail to follow, short enough to stay listenable.

Because SpeechSpark is a generated neural voice, spell acronyms with comma pauses when speaking: `A, I` — never `AI` or `A I` — plus `C, L, I`, `S, T, T`, `M, C, P`, `W, A, V`, `F nine`, and `C, T, R, L plus U`. Do not write `AI`, `CLI`, `STT`, `MCP`, `WAV`, `F9`, or `Ctrl+U` in spoken update text unless the desired pronunciation has been verified. Visual code blocks and on-screen labels can retain standard spelling.

## Pitfalls

- **Never use `paplay`, `ffplay`, or any other player** for spoken content —
  user-enforced rule, saved in permanent memory. Only the client `--speak` above.
- **Don't narrate every tool call** — narrate milestones and deviations, not
  keystrokes. A running commentary of "running tests… still running…" is
  noise.
- **Timeouts**: allow 30–45s for the speak call (TTS + playback); it blocks until the device drains.
