# Goal — editor polish and detached sync

Date: 2026-12-28
Base: `main` at `533e2f1`
Branch: `feat/editor-polish`

## Outcome

1. **Single-click vs double-click:** function rows (`FunctionList`, `ModuleTree`, search) keep
   single-click selection only; double-click calls `openFunctionInEditor`, selects the function,
   opens its parent file and passes an `EditorReveal` (`fnId`, `startLine`, `endLine`).
2. **Detached selection lockstep:** workspace sync now travels both ways, carries `openFile` and
   `reveal`, uses monotonic stamps plus a hello welcome so a popped-out inspector cannot roll back
   the main window's selection or accept stale replies. Graph refresh preserves the current valid
   selection instead of resetting to the saved `selectedFnId`.
3. **In-file function highlight + assistant scope:** CodeMirror applies a warm amber/graphite line
   decoration across the function's line span and scrolls it into view; `selectFunction` keeps the
   Assistant and Live Operator scoped to the exact function.
4. **Hover-only fold gutter:** custom combined line-number + fold gutter replaces the separate
   fold gutter; crisp tabular numbers by default, fold arrows appear inside the same slot on hover
   (collapsed lines keep `▸` visible) with zero gutter width change.
5. **Quote selection to Assistant/Live Operator:** selecting lines in `FileEditor` shows a compact
   `Quote to Assistant` action (also `Ctrl/Cmd+Shift+L`); the exact `{path,startLine,endLine,text}`
   range lands in `AssistantProvider.quotedRanges`, is broadcast across windows, rendered by the
   shared composer chips in both the docked Assistant and Live Operator, and rides the hidden
   prompt tail. Edge stickers now reserve drawer clearance so TASKS/WATCHERS never cover editor
   code.

## Follow-up — quote opens the owning surface

Posting a quote now reveals the Live Operator and expands its composer when the operator is
enabled, closing the assistant dock if it was hiding the HUD; otherwise it reveals the reachable
Assistant panel (docking or focusing it) without closing the file editor. Remote quotes received
from a detached window also reveal the target surface in the receiving window.

## Verification

- `bash ui/build.sh` -> rebuilt `ui/dist`
- `npm --prefix ui test` -> 243 passed
- `npm --prefix ui run check` -> `UI_CHECK_OK (249 source files)`
- `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 650 files, 61 debt entries`
- `bash scripts/check-culture.sh` -> `CULTURE_OK`
- Browser smoke on temp `sample_app` copy (port 4322):
  - single-click scoped `gradeSentenceExercise` with no editor; double-click opened
    `src/study/grading.ts`, rendered 25 highlighted lines starting at the declaration;
  - fold gutter had 0 `.cm-foldGutter` nodes, stable 27.5px width, default arrow opacity 0, and
    clicking a foldable line showed `▸` with number opacity 0;
  - quoting selected lines attached `src/study/grading.ts:1-3` and the same chip appeared in the
    docked Assistant and Live Operator HUD;
  - with the file editor open, the watcher sticker docked at right `566px` (`right=708`) clear of
    the drawer left edge `714` and editor `715`;
  - two tabs (main + `?panel=inspector`) stayed locked on function changes in both directions
    (no rollback after 2.2s), and double-clicking in the popup opened `src/legacy/helpers.js` with
    the same 9 highlighted lines in both windows; popup quote broadcasts reached the main HUD.
