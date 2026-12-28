# Goal — Markdown file preview toggle + movable stickers

Date: 2026-12-28
Base: `main` at `8d0a61c`
Branch: `feat/file-md-preview-movable-stickers`

## Outcome

1. **Markdown preview inside the file editor:** Markdown files (`.md`/`.markdown`) get a compact
   `Preview` / `Edit` toggle in the file header (`data-file-markdown-toggle`). Preview renders the
   live editor buffer with `react-markdown` + `remark-gfm` inside `data-file-markdown-preview`;
   editing stays on the CodeMirror host so autosave, conflicts, external refresh and Ctrl+S keep
   working. Header extracted to `FileEditorHeader.tsx`, preview to `FileMarkdownPreview.tsx` to
   keep `FileEditor.tsx` under the 450-line cap (408 lines).
2. **Movable stickers:** Tasks and Watchers stickers share `useStickerDrag` (`stickerDrag.ts`) and
   geometry in `stickerPlacement.ts`. Dragging moves vertically and horizontally while the
   assistant dock is open; with the assistant closed the sticker always pins to the right viewport
   edge (`right-0`, no inline right) and drag only changes its vertical position. Positions
   persist in localStorage under `fnscope-sticker-position:<tasks|watchers>`; drags suppress the
   button click, and default tops moved down (Tasks 128px, Watchers 168px) so they clear the file
   editor header.

## Verification

- `bash ui/build.sh` -> rebuilt `ui/dist`
- `npm --prefix ui test` -> 238 passed
- `npm --prefix ui run check` -> `UI_CHECK_OK (236 source files)`
- `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 637 files, 61 debt entries`
- `bash scripts/check-culture.sh` -> `CULTURE_OK`
- Browser smoke (temp project, port 4317/4318):
  - README.md opens; header toggle switches to rendered Markdown (`Demo Plan` heading + table),
    toggle back restores CodeMirror; console errors `[]`.
  - Watcher sticker default closed at right edge (`x=1179`, `top=168px`, class `right-0`); drag
    closed moved `top` only, `right` stayed pinned; open assistant moved right to `340px`; second
    drag moved to `right=1092px`, `top=86px`; closing assistant snapped back to right edge
    (`x=1179`) while keeping `top=86px`; console errors `[]`.
