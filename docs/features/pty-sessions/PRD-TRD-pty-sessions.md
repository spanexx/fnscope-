# PRD-TRD — PTY session registry (item 1)

## Goal

Give fnscope a server-owned registry of interactive and command PTY sessions, with raw streaming
for xterm.js and ANSI-stripped digests for the assistant.

## Behaviour

- Create a user shell or an agent command session; list, read, write, resize, stream and delete it.
- Status is `idle | running | awaiting_input | exited`; `awaiting_input` is the wire spelling.
- Raw output streams as base64 SSE events; status changes stream as JSON events.
- The output route returns the stripped tail, command, exit code, duration and digest.
- Digest: header + newest 5 lines on exit 0, newest 25 on non-zero, 1,200 chars.
- Deleting a session kills the child/process group and removes it.
- At most 32 sessions; rows/cols clamped; session ids registry-generated. At the cap the oldest
  exited session is evicted; exited sessions expire by owner TTL (see terminal-lifecycle); server
  shutdown and project removal kill owned process trees.
- All routes return 403 when the listener is not loopback.

## Non-goals

- No remote terminal or auth.
- No shell-integration prompt markers.
- No file transfer, scrollback persistence across server restart, or terminal multiplexing.
- No UI in this item.

## Acceptance

1. `strip_ansi` removes CSI/OSC/DCS/charset sequences; CR spinner and backspace cleanup work.
2. Digest picks the newest 5/25 lines and never exceeds 1,200 chars.
3. A command session exits with the right code and a clean digest.
4. A user shell accepts input (including `\r`), returns a tail, and resizes.
5. Session cap/status/owner are exposed; unknown ids are 404.
6. SSE emits raw bytes and status; deleting kills the session.
7. Non-loopback listeners return 403 for every terminal route.
8. `cargo fmt`, `cargo test --workspace`, `check-culture` pass.

## Evidence

`docs/features/pty-sessions/VERIFY-pty-sessions.md`.
