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
  - `reportTakeover(id)` / `subscribeTakeover(fn)`.
- `ui/src/terminal/Terminal.tsx`
  - header tab strip; Cards body kept mounted; PTY body maps sessions to hidden `PtyTerminal`s;
  - first open creates a user shell; failure selects Cards and shows a plain message.
- `ui/src/App.tsx`/`AssistantPanel.tsx`: pass terminal session selection only; agent verbs are item 3.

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
