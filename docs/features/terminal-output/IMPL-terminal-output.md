# IMPL — terminal output

## Files

| Area | Files |
| --- | --- |
| Document model | `ui/src/terminal/document.ts` |
| Registry | `ui/src/terminal/registry.ts` |
| Adapters | `ui/src/terminal/formatters/{fnscope,json,diff,listing,table,tests,generic}.ts` |
| Renderer | `ui/src/terminal/RenderDocument.tsx` |
| Panel | `ui/src/terminal/Terminal.tsx`, `ui/src/input.css` |
| Runner | `apps/desktop/src-tauri/src/terminal.rs` |

## Document model

`TerminalDocument { version: 1, blocks, truncated? }` with blocks: heading, text, code, table,
keyValue, list, tree, json, callout, metrics, diff, raw. Formatters return data only; no HTML.
`clampDocument` enforces 240 blocks / 120k characters.

## Adapters

- `fnscope` (priority 100): scan/open headings, `scanned`/`stored` metrics (deduped, stored wins),
  store/manifest/UI paths, enrich notes, forgot/error/warning callouts, JSON passthrough.
- `json` (90): a single JSON value or NDJSON records.
- `diff` (80): unified diff lines.
- `listing` (70): PowerShell `Directory:`/`Mode LastWriteTime Length Name` tables, Unix `ls -l`,
  plain name lists; name cells carry dir/file/link markers.
- `table` (60): generic header + dashed separator with aligned columns.
- `tests` (50): test-runner summaries and failure names.
- `generic` (0): ANSI-free text grouped into paragraphs, headings, lists, key/value and
  error/warning/success tones.

The registry is ordered by priority. Adding a tool means adding one adapter; the renderer and
panel do not change.

## Dock

`.ws-terminal` is `position: fixed` with side margins above the footer. It is no longer a flex
sibling of `.ws-body`, so the canvas height is unchanged. The order is resize handle, header,
output, input row; the input sits at the bottom and autocomplete opens upward from it. A maximize
control expands the dock between header and footer (`data-maximized`), hides the resize handle,
and restores the saved height on toggle. `terminalMaximized` lives in the UI state, so closing and
reopening the dock or restarting the app preserves the view.

## Runner

- Windows: `powershell -NoLogo -NoProfile -WindowStyle Hidden -Command`, plus
  `CREATE_NO_WINDOW` via `CommandExt::creation_flags`.
- Unix: `$SHELL` or `sh -lc`.
- `NO_COLOR=1`, `FNSCOPE_TERMINAL=1`, `FNSCOPE_NO_OPEN=1`.
- `read_bounded` drains each pipe but keeps at most 256 KiB and returns a truncation flag.
- `cd` is interpreted for the session directory; a successful `cd` is rendered as a working
  directory block.

## Panel

Each command entry shows the prompt, command, status/duration, and either the formatted document or
the raw text when Raw is on. A notice entry reports the workspace refresh. Browser lane renders a
"Desktop only" callout.

- The log always snaps to the newest command after an entry changes, including when the user had
  scrolled up; a second frame handles tall documents.
- **History** shows every command (newest first) with status/duration, a click jumps back to that
  entry, and **Copy log** copies the raw command/transcript text.
- **Autocomplete** ranks recent history first, then a curated cross-platform starter list
  (`ls`, `dir`, `pwd`, `cd`, git/cargo/npm, `fnscope scan|open|projects|forget`). Up/Down moves
  through suggestions, Tab completes, Enter runs exactly what is typed, Escape closes.
- The prompt is never `disabled`; `aria-busy` and the header status show a running command. Enter
  is guarded by the existing busy check, and an effect refocuses the prompt when busy clears.
- Path-aware completion: after a command that takes a path, the last token is completed from the
  current session directory. `cd` lists directories only; `ls`, `cat`, `type`, `code`, `node` etc.
  list files and directories. Quoted paths with spaces stay one argument. History is persisted
  (last 50 commands) with the UI state.
- Built-ins: `clear` / `cls` clear the log like the header button; `help` opens the shortcut and
  command reference. `Ctrl+L` still clears.

## Tests

- `ui/scripts/test-lib.mjs`: listing table + row kinds, JSON, fnscope metrics/dedup, generic table,
  error tone, ANSI stripping, suggestion ranking, path-context detection and quote handling. UI
  suite now **21 passed**.
- `apps/desktop/src-tauri/src/terminal.rs`: scan/cd tokenizer tests, bounded reader, extended
  Windows-prefix and directory-completion tests.
- Desktop crate cross-checked for `x86_64-pc-windows-gnu`; CI builds Windows/Linux/macOS.
