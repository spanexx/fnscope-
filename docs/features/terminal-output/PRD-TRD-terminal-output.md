# PRD-TRD — terminal output

**Status:** Locked (see `GRILL-terminal-output.txt`).

## Layout

- The terminal is a `position: fixed` dock above the provenance footer, with a top resize handle.
  It no longer participates in the `.ws-shell` flex column, so the canvas keeps its full height.
- The panel stays bottom-docked. Order inside the panel: resize handle, header, output, input row.
- Output scrolls above the input; the input stays anchored at the bottom of the panel.
- Autocomplete opens upward from the input so it stays inside the dock.
- A maximize button fills the space between the header and footer (full width, no side margins);
  the restore icon returns to the saved height. The resize handle is hidden while maximized.
  `terminalMaximized` is persisted with the UI state, so closing/reopening or restarting keeps it.
- Narrow windows keep the same dock with smaller side margins.

## Document format

```ts
TerminalDocument {
  version: 1;
  blocks: TerminalBlock[];
  truncated?: boolean;
}
```

Block kinds: `heading`, `text`, `code`, `table`, `keyValue`, `list`, `tree`, `json`, `callout`,
`metrics`, `diff`, `raw`. Text tones: `default`, `muted`, `ok`, `warn`, `err`, `accent`.

A formatter returns this document; `RenderDocument` is the only renderer. Blocks never carry HTML.

## Detection registry

Priority order:

1. `fnscope` adapter — scan/open summary lines, store/UI paths, enrich counts, errors.
2. JSON — a single JSON value or NDJSON lines.
3. Diff — unified diff hunks.
4. Listing — PowerShell `Directory: / Mode LastWriteTime Length Name` and Unix `ls -l`.
5. Table — header plus dashed separator with aligned columns.
6. Tests — `test result: ok/FAILED` summaries.
7. Generic — ANSI-stripped text with error/warning/success tones, headings, lists and key/value
   groups.

Unknown tools always fall through to generic, never to an error.

## Cross-platform runner

- Windows: `powershell -NoLogo -NoProfile -WindowStyle Hidden -Command <line>` plus
  `CREATE_NO_WINDOW` (`0x08000000`) so no console flashes.
- Unix: `$SHELL` when set, otherwise `sh -lc <line>`.
- `cd` is interpreted for the session directory on both platforms.
- Output is capped at 256 KiB per stream; the result carries `truncated` and the UI shows a notice.
- `NO_COLOR=1` and `FNSCOPE_TERMINAL=1` are set for child commands.

## UI behaviour

- Each command is a card: prompt + command, running/ok/error status, duration, then the formatted
  document. `Clear` resets; `Raw` toggles the raw text for the current entries.
- The prompt stays enabled and focused while a command runs; Enter is ignored until busy clears,
  then focus returns. Formatting the output never takes the cursor away.
- Autocomplete ranks recent history first, then a cross-platform starter list. Path-aware
  completion asks the backend for entries under the session directory: `cd` directories only,
  `ls`/`cat`/… files and directories, quoted spaces kept as one argument. Up/Down moves, Tab
  completes, Enter runs the typed command. History is persisted with the UI state (last 50).
- A successful `fnscope scan|open` refreshes the workspace as before.
- Browser lane shows the desktop-only notice as a callout.

## Out of scope

- Full PTY/ANSI emulation and streaming output.
- Runtime-loaded formatter plugins (the registry is shaped for it, but ships compile-time).
- Parsing arbitrary progress bars; the command runner captures final output.
