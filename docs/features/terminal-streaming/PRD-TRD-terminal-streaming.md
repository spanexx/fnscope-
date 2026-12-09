# PRD-TRD — live terminal output (2026-12-09)

## Goal

Make the desktop terminal show stdout/stderr while a command runs, instead of only after exit.

## Behaviour

- Enter starts the process immediately.
- The command row switches to `running` and shows live output.
- The UI polls every 120 ms; only new text is transferred.
- On exit, the accumulated text goes through the existing formatter and the row becomes
  `done`/`exit N`.
- `cd` and an empty command finish synchronously.
- A Stop control cancels the process; the row ends with `exit -1` and a cancellation note.
- Timeout remains 120 s; output remains capped at 256 KiB with a truncation notice.
- `terminal_run` stays available for one-shot callers; the panel uses start/poll/cancel.

## Non-goals

- No PTY, interactive stdin, prompts or TUI apps.
- No persistent shell between commands.
- No browser-lane execution (the existing desktop-only notice remains).
- No change to terminal formatters or command history.

## Acceptance

1. A command that writes early and sleeps shows its first line before exit.
2. Output appears in the raw live block and is replaced by the formatted document on exit.
3. Exit code, duration, timeout, truncation and workspace invalidation match the old runner.
4. `cd` updates the session directory without a poll cycle.
5. Stop kills the process and returns a finished result.
6. Browser lane still shows "Desktop only" and runs nothing.
7. UI tests, `UI_CHECK_OK`, culture and the desktop build check pass.

## Evidence

`docs/features/terminal-streaming/VERIFY-terminal-streaming.md`.
