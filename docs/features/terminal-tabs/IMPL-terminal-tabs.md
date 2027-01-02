# IMPL — hybrid terminal tabs (item 2)

## Dependencies and build

- `ui/package.json`: `@xterm/xterm` 6.0.0, `@xterm/addon-fit` 0.11.0.
- `ui/build.sh`: append `node_modules/@xterm/xterm/css/xterm.css` after Tailwind, before esbuild.
- `ui/src/input.css`: `.ws-terminal`/`.xterm` sizing overrides only; no inline script.

## Data and state

- `ui/src/lib/types.ts`: `TerminalSessionView`, `TerminalOutput`, owner/status unions.
- `ui/src/api.ts`: create/list/input/resize/output/delete functions plus an EventSource helper.
- `ui/src/state/uiState.ts`: `terminalTab` (default `pty`), `terminalSessionId` (default null);
  normalize/hydrate/persist them.

## Components

- `ui/src/terminal/PtyTerminal.tsx`
  - creates `Terminal` + `FitAddon` once per session;
  - seeds from `fetchTerminalOutput`, then opens `EventSource` and decodes base64 output;
  - `onData -> writeTerminalInput` (so `\x03` works);
  - ResizeObserver + fit -> `resizeTerminalSession`;
  - status events update the tab dot; first manual key reports takeover for agent sessions;
  - disposes xterm/SSE on unmount.
- `ui/src/terminal/TerminalTabs.tsx`
  - pinned Cards tab, PTY tabs, `+`, close; selection writes uiState.
- `ui/src/terminal/takeover.ts`
  - `createTakeoverGate(owner)` / `reportTakeover(id)` / `subscribeTakeover(fn)`; only real xterm
    `onKey`/paste claims takeover, protocol replies do not.
- `ui/src/terminal/tabs.ts`
  - roving tab id/order helpers for keyboard navigation.
- `ui/src/terminal/Terminal.tsx`
  - header tab strip; Cards body kept mounted; PTY body maps sessions to hidden `PtyTerminal`s;
  - first open creates a user shell; failure selects Cards and shows a plain message.
- `ui/src/terminal/PtyTerminal.tsx`
  - gap event re-seeds from the output tail and shows a notice; EventSource error does a liveness
    read (404 -> onGone), one bounded reconnect, then a manual Reconnect banner.
  - `screenReaderMode`, serialized input writes, fit gated on visibility.
- `ui/src/terminal/TerminalTabs.tsx`
  - tablist holds only tab stops; `+` and notice live outside; `aria-controls`/tabpanels, roving
    Left/Right/Home/End, Delete closes, status is in the aria-label.
- `ui/src/App.tsx`
  - the existing Cards `terminal.run` queue selects Cards so its output is visible.

## Decisions

- **PTY default, Cards pinned.** Matches manual typing and interactive commands.
- **Tail then SSE.** Covers the live-only SSE gap without replaying raw history.
- **Hidden, not unmounted.** Scrollback survives.
- **No worker.** CSP stays strict.
- **Build-time scan exemption.** xterm's stack-parser regex embeds a URL scheme whose prefix looks
  like a drive path. `check-ui.mjs` replaces that one scheme literal before the path scan; the
  bundle is unchanged and runtime matching is identical.

## Gate

`npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
`bash scripts/check-culture.sh`. No version bump.

## Delivery note — 2026-12-30 detached terminal reliability

- Detached terminal windows set `terminalTab: 'pty'` on boot, pass `autoFocus` to focus xterm on
  mount/window activation (`PtyTerminal` focus listener + `focusRequest`), and
  `useTerminalSessions` forces `terminalTab: 'pty'` whenever a live session is selected so a stale
  saved Cards tab cannot swallow `Ctrl+C`.
- `Terminal.tsx` cancels a Cards run only on explicit close or `pagehide` (detach unmount keeps it
  alive) and handles `Ctrl+C` in the Cards input by cancelling the active run; the help document
  moved to `terminal/helpDocument.ts` to stay under the line cap.

## Delivery note — 2026-12-30 scope cwd and UX simplification (D-123)

- `routes/terminal_routes.rs` adds `scopeId` on create, `SessionView.scopeId`, and
  `GET /api/terminal/scope-cwd?scopeId=` (`terminal/session_parts/core.rs`/`helpers.rs`/
  `runtime.rs` propagate the bound scope); explicit `cwd` still overrides. `ui/src/api/terminal.ts`
  fetches the scoped cwd; `useTerminalSessions`/`TerminalTabs` create/select a scope-bound shell
  when the active project changes. `Terminal.tsx` drops the Cards suggestion popup and relabels
  Cards as Commands with a single-row header. Module manifest tightened after the split.
- Verification: `npm --prefix ui test` → 264 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (311 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`;
  `cargo fmt --all -- --check`; `cargo test -p fnscope-server terminal_ -- --test-threads=1` →
  8 passed including `terminal_scope_cwd_starts_a_session_in_the_canonical_scope_root`.
- Verification follow-up: shortcut help still said `Clear the Cards terminal log` after the
  Cards → Commands relabel; `SHORTCUT_CATALOG` now says `Clear the Commands terminal log`.
- Issue #182 lifecycle follow-up: `mergeTerminalSessions` now reconciles against the authoritative
  server list and drops reaped/evicted tabs; see `docs/features/terminal-lifecycle/` and contract
  §76.
