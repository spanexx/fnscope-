# PRD-TRD — hybrid terminal tabs (item 2)

## Goal

Put persistent xterm.js PTY tabs beside the existing Cards terminal, using the server's session
registry, without losing the Cards runner or browser-lane honesty.

## Behaviour

- The terminal header hosts a tab strip: pinned `Cards`, PTY tabs with title/owner/status/close, `+`.
- PTY is the default tab; the first open creates one user shell if none exists.
- Inactive PTY tabs stay mounted and hidden, preserving scrollback.
- Each tab has an xterm instance, fit addon, resize POST, input POST, and SSE output/status.
- On mount, the stripped output tail seeds the screen before SSE attaches.
- `Ctrl+C` arrives as `\x03` through `onData` like any other key.
- Detached terminal windows force the PTY tab when a live session is selected and auto-focus xterm
  on mount and window activation so `Ctrl+C` reaches the PTY; detaching keeps a Cards run alive,
  while explicit close/pagehide cancels it and `Ctrl+C` in Cards cancels the active run.
- A first manual key in an agent-owned tab emits a takeover event.
- Cards remains exactly the existing start/poll/cancel runner and "Desktop only" browser notice.
- xterm CSS is appended to the embedded stylesheet; no worker.

## Non-goals

- No agent verbs (`run/send/read`) in this item.
- No session persistence across server restart.
- No xterm addon that needs a worker.
- No remote terminal.

## Acceptance

1. Two PTY tabs can run independently; `cd` in one does not affect the other.
2. `Ctrl+C` stops a looping command through the PTY.
3. Switching to Cards and back preserves PTY scrollback and Cards entries.
4. Closing a tab deletes the session; inactive tabs do not leak SSE connections.
5. The first open of the panel selects a working PTY tab; failure falls back to Cards with a plain
   message.
6. Browser lane shows Cards "Desktop only" but PTY tabs work.
7. `npm test`, `UI_CHECK_OK`, `ui/build.sh`, `check-culture` pass.

## Scope working directory and UI simplification (2026-12-30)

- `POST /api/terminal/sessions` accepts additive optional `scopeId`; `SessionView` echoes the
  bound `scopeId` when supplied. A loopback-only `GET /api/terminal/scope-cwd?scopeId=` resolves
  the canonical project root for that scope (400 for missing/unknown scope).
- When a create omits `cwd`, a supplied `scopeId` starts the shell in that canonical scope root;
  an explicit `cwd` still wins. Sessions without `scopeId` keep the previous behavior.
- The terminal header is a single compact row (tabs + add/close), Cards is relabeled `Commands`,
  and the suggestion popup above the command input is removed for a simpler native-terminal feel.
- Changing the active scope selects/creates a shell scoped to the new project root; old tabs stay
  open, and pre-existing sessions without `scopeId` are not reused for a scope.
- Session reconcile is authoritative: when the server reaps/evicts a session, the 1.5 s dock poll
  drops its tab instead of unioning forever (see `docs/features/terminal-lifecycle/`).

## Evidence

`docs/features/terminal-tabs/VERIFY-terminal-tabs.md`.
