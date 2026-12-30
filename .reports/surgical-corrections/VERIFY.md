# Surgical corrections 1–15 — browser verification

- Branch: `fix/inline-explorer-create` (stacked on `fix/live-operator-horizontal-resize`; PRs
  #128, #129, #131–#142 plus the inline-explorer PR)
- Runtime lane: WSL Debian, fresh temp DB outside the repo, mock LLM on `127.0.0.1:4399`,
  server `http://127.0.0.1:4315` (`tests/fixtures/sample_app` scope, rewritten to 13 clean
  files before final search/quote captures).
- Screenshots: `01`–`14` in this directory (stale modal/HUD-overlap captures replaced).

## Hard known checks and evidence

| Correction | Visible / runtime evidence | Screenshot |
| --- | --- | --- |
| 1 status bar icon controls | Status bar has icon-only Live Operator + Source Control; no duplicate invoke/Live Operator strip in composer. | `01-status-bar-desktop-header.png` |
| 2 assistant side rail | Detached assistant (`?panel=assistant`) shows bounded Tasks/Watchers/Blueprint State, `0/2`, enable hint; no HUD, no detach button, one composer. | `02-assistant-side-rail.png` |
| 3 active-provider model picker | Model picker lists only active-provider `mock-model` with reasoning state. | `03-model-picker-active-provider.png` |
| 4 done-patch Blueprint traceability | Rust store/model/server tests green; schemaIds/draftIds enforcement + WARN backstop. | `02-assistant-side-rail.png` |
| 5 detached panels | Detached assistant and terminal load cleanly; HUD no longer leaks into panel windows. | `02-assistant-side-rail.png`, `05-detached-terminal.png` |
| 6 API workbench | Bounded ROUTES/SCENARIOS/VARIABLES; detached window wiring; overlay `z-index:130` above HUD. | `06-api-workbench.png` |
| 7 Load simulation | Grouped cards, target summary, full-width amber run button, centered empty state; no horizontal scrollbar; no HUD overlap. | `07-load-simulation.png` |
| 8 desktop header + API workspace | Desktop title bar/menu row; API workspace icon+text far right of status bar. | `01-status-bar-desktop-header.png` |
| 9 desktop shell + shortcuts/help | Help → Keyboard shortcuts dialog shows new file / Save As entries and updated Commands copy (no stale suggestion popup text). | `09-shortcut-help.png` |
| 10 IDE file management | Inline sidebar New File (`sdk` created on Enter, no modal, empty content, plain text), inline New Folder (`sdk-folder` directory + tree row), explorer context menu (`New File`, `New Folder`, `Find in Folder…`, `Copy Path`, `Expand All`…), TypeScript content hint offers `sdk.ts` and renames. | `10-file-inline-create.png`, `10-file-inline-folder.png`, `10-explorer-context-menu.png`, `10-language-hint.png` |
| 11 quote comment | Selected line shows quote bar with 250px comment input; full comment visible and submits. | `11-quote-comment.png` |
| 12 repo search modal | `tokenize` → `11 matches in 13 files` from `GET /api/scopes/default/search`. | `12-repo-search.png` |
| 13 terminal scope cwd + UX | Docked/detached terminal starts in canonical scope root, single-row header, `Commands` tab. | `13-terminal-scope-cwd.png`, `05-detached-terminal.png` |
| 14 Live Operator horizontal resize | Persisted width drag 420→560, double-click reset; handle now keyboard-focusable with arrow keys and ignores non-drag clicks. | `14-live-operator-width.png` |

## Bugs found and fixed

1. Open-file delete 404 race (item 10): `fileMutationGuard` holds mutated paths; `FileEditor`
   skips held paths; fresh-tab retest clean.
2. Stale shortcut copy after Cards → Commands: updated catalog + terminal help copy.
3. Critic P1: Live Operator HUD leaked into detached panel windows/overlays and remote quote
   delivery revealed it. Fixed with `!PANEL_WINDOW` HUD gate, reveal only on shared quotes,
   API workbench `z-[130]`.
4. Critic P2 fixes: AssistantHeader conditionally omits detach button in panel windows; LoadTab
   hides horizontal scrollbar; quote comment input widened; HUD width handle keyboard arrows +
   moved guard; ConfirmDialog danger tone for delete/remove scope; stale suggestion copy removed.

## Gates

- `npm --prefix ui test` → 266 pass, 0 fail
- `npm --prefix ui run check` → `UI_CHECK_OK (319 source files)`
- `bash ui/build.sh`, `bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh` → pass
- `cargo fmt --all -- --check`; `cargo test -p fnscope-server part25 -- --test-threads=1` → 2 pass
- Fresh-tab browser console errors: 0 for inline create/folder/hint/context menu/quote/search.
- Recursive file tree follow-up: browser showed top-level `src` folder with nested `events`,
  `legacy`, `nlp`, `study`, `utils` indented beneath (`src/nlp/classifier.ts`, `roles.ts`,
  `tokenizer.ts`), root files `package.json`/`README.md` at the bottom, no `(root)` group;
  expanding `src/nlp`, switching to Entry points and back kept `src`/`src/nlp` expanded and
  `clamp` was not force-revealed/scrolled. Screenshot `08-recursive-file-tree.png`.

## Critics

- Behavior & Experience: FAIL at first pass (P1 HUD leak + P2 items) — all P1 and P2 code items
  fixed above; re-verified in browser lane.
- Metrics & Efficiency: PASS (P2 notes: zero cap headroom, bundle +1.98%, truncated search
  `scannedFiles` semantics; no runtime regression).
- Reliability & Edge Cases: PASS (P2 notes: search `limit=0` clamp semantics, body limit fixed,
  search scan budget follow-up, held signal retry deferral).
