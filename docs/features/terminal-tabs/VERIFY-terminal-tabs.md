# VERIFY — hybrid terminal tabs (item 2)

## Commands and real output

- `npm --prefix ui test` → **94 passed, 0 failed** (uiState, takeover gate, gap frame, first-open
  fallback, roving ids, per-session input order).
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (131 source files)`.
- `bash ui/build.sh` → `dist/app.js 1133095`, `dist/app.css 55451`; xterm CSS appended after
  Tailwind; no bundle rewriting.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.

## Implemented

- `@xterm/xterm` 6.0.0 + `@xterm/addon-fit` 0.11.0; no worker addon.
- Tab strip: pinned Cards, PTY sessions with owner/status/close, `+`; PTY default; first open creates
  a user shell; creation failure falls back to Cards with a notice.
- `PtyTerminal`: xterm instance per session, hidden-but-mounted, tail seed then live SSE, onData ->
  input (Ctrl+C = `\x03`), ResizeObserver -> POST resize, status events, takeover on first key.
- `Terminal.tsx` keeps the Cards body mounted and unchanged; Cards-only header actions hidden in PTY.
- `takeover.ts` reports manual user input in agent tabs; AssistantPanel cancels a matching pending
  terminal.send chip.

## Pending

- Browser smoke: two PTY tabs, `cd` persistence, Ctrl+C, Cards scrollback on switch, close/delete,
  first-open fallback. This will be run after item 1's race fixes are rebased in.
- The xterm bundle contains a URL scheme that looks like a drive path; `check-ui.mjs` strips that
  one literal for the scan. The bundle is not modified.

## Risks

- SSE is live-only; the tail seed can straddle output produced between the fetch and connect.
- Hidden xterm tabs are not fitted until visible; the fit addon is gated on real size.
- Cards remains desktop-only; PTY works in the browser lane.
- No version bump or installer rebuild.
