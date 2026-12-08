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
input row, output. The panel stays bottom-docked; output scrolls under the input.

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

## Tests

- `ui/scripts/test-lib.mjs`: listing table + row kinds, JSON, fnscope metrics/dedup, generic table,
  error tone, ANSI stripping. UI suite now **19 passed**.
- `apps/desktop/src-tauri/src/terminal.rs`: scan/cd tokenizer tests plus a bounded-reader test.
- Desktop crate cross-checked for `x86_64-pc-windows-gnu`; CI builds Windows/Linux/macOS.
