# Goal: Source Control module, status-bar drawer and scrollable diff popover

Date: 2026-12-28
Worktree: isolated `agent-worktree feature source-control` checkout (path omitted in this portable ledger)
Branch: `feature/source-control`
Base: `main` at `1862009`
Model policy: all implementation subagents inherit the current session model; simple read-only critics may use the free model.

## Contract

- **Outcome** â€” one black-box `source_control` domain across store, server and UI; a Source Control overlay drawer opened from the bottom status bar that lists changed blueprints/artifacts and changed files with a scrollable diff viewer; the Node View `ChangeDiffPopover` scrolls vertically and horizontally without clipping and opens the drawer focused on its item.
- **Acceptance evidence** â€” origin pack and contract Â§61; wave 1 behavior-preserving module extraction with existing tests green; wave 2 store/server tests for artifact events and unified route; UI helper/source tests; `cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`, `bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh`; browser lane proof; 2-3 read-only critics.
- **Scope** â€” `crates/fnscope-store`, `crates/fnscope-server`, `ui/src`, `ui/dist`, `docs/contract/rust-api.md`, `docs/features/source-control/`, `docs/drift.md`, `scripts/modularity-debt.txt`, `.reports/goal-source-control.md`. No Git executable integration; no breaking route/schema changes; no release tags.
- **Authority** â€” delegated design decisions inside this contract; AGENTS.md wins on commits/merges: no commit, push, PR, merge or release by the agent. Human gates remain with the user.
- **Stop conditions** â€” locked contract change needed, scope expansion, repeated failure without new information, or human gate.

## HKCs (browser lane, locked before testing)

1. Bottom status bar shows `Source Control` trigger with a pending-count badge; clicking opens the right-side overlay drawer; X, Esc and backdrop close it cleanly.
2. Drawer `Changes` tab lists at least one changed blueprint/artifact (e.g. created schema/draft) and changed file rows when graph changes exist, with counts and subtitles.
3. Selecting a blueprint row shows header/type chip and a scrollable before/after diff; selecting a file row shows diff with line-number gutter.
4. Node View change badge opens `ChangeDiffPopover`; the diff body scrolls vertically and horizontally without clipped right-edge text; Split/Unified toggles; `Open in Source Control â†’` opens the drawer focused on that item.
5. Clean console and network for fresh tab; existing `/api/scopes/{id}/changes` and change-blueprint routes still respond.

## Iterations

### 1 â€” 2026-12-28 (anchor + origin pack)
Action: isolated worktree via `agent-worktree feature source-control --allow-dirty` (pre-existing untracked main files `.reports/goal-assistant-stage-control.md` and `scripts/build-install-fnscope.sh` left untouched; recorded exception because the CLI refuses a dirty tree and those files are not ours). Inspected `graph_changes.rs`, `graph_diff.rs`, `graph_write.rs`, `change_blueprints.rs`, `changes_routes.rs`, `changes.rs`, `rescan.rs`, `changeFeed.ts`, `changeBlueprints.ts`, `ChangeDiffPopover.tsx`, `ChangeBlueprintsPanel.tsx`, App/views/ProvenanceStrip/tests. Wrote GRILL/PRD-TRD/IMPL and this ledger.
Verification: baseline pending.
Next: implement Wave 1 extraction.

### 2 â€” Wave 1 extraction and Wave 2 artifact events
Action: moved store/server/UI change code into `source_control` black-box modules with compatibility facades; added schema 32 `source_control_artifacts`, store recording hooks for blueprint/schema/draft/goal/skill/annotation/change-blueprint mutations, unified `/api/scopes/{id}/source-control` + `/review` routes. Updated debt manifest (removed old 464-line panel, tightened App 3509/NodeView 1436).
Verification: `cargo test -p fnscope-store --lib` 113 passed; targeted server `source_control_route` passed; `cargo fmt --all -- --check` pass; `CULTURE_OK`; `MODULARITY_OK`.
Failure: two initial test expectation bugs (artifact subtitle saw `++ current` header as first added line; schema upsert test omitted schema id) fixed in code/test; initial UI build used an unquoted esbuild define so `production` was undefined and the browser page was blank. Fixed by rebuilding `dist/app.js` through Node esbuild API with `"production"` quoted; UI served and rendered.

### 3 â€” Wave 3 UI deliverables
Action: added status-bar `SourceControlTrigger`, overlay `SourceControlDrawer` (Changes/History, grouped blueprints/files, diff viewer, close paths), redesigned `ChangeDiffPopover` (bounded vertical/horizontal scroll, visible slim scrollbar, bottom fade, Split/Unified, gutter bars, Open in Source Control), `useSourceControlHost`/`SourceControlHost`, and drawer drag/keyboard resize persisted in localStorage. Added file-editor Source Control awareness (`sourceControlForFile`, header `N unreviewed`/`Accepted` + Accept, amber pending / green accepted CodeMirror line decorations).
Verification: `node --test ui/scripts/test-lib.mjs` -> 247 passed; `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (268 source files)`; browser lane (fresh tab, fresh temp DB, mock 4399, server 4325, ui_hash `2db90b82325d3a33`) proved drawer open/close (X/Esc/backdrop), changed blueprint/file rows, horizontal diff overflow, popover 310/1120 vertical + 602/1285 horizontal scroll with fade clear after scroll, Split toggle, Open in Source Control focus, drag resize 764->922, editor 3 unreviewed/53 pending lines -> Accept -> Accepted/53 accepted lines, clean console `[]`. Existing `/changes` and `/change-blueprints` remained 200.

### 4 â€” Wave 4 gates and critics
Gates so far: `cargo fmt --all -- --check` pass; store tests re-run after atomicity split; server targeted route pass; full server lib 524 pass + 4 pre-existing environment failures (WSL Node 20 vs Node 22+, rustc/node 5s timeout on shared target); UI 247 pass; UI check 269 source files; culture OK; modularity OK.
Critics (read-only, current session model):
- Behavior & Experience critic: initial FAIL (P1 stale Source Control after edits/reviews; P1 editor Accept did not clear canvas badges and drawer had no file review; P2 selection reset, split gutter mismatch, resize floor). Fixed P1/P2 above; focus trap left as non-blocking P2 follow-up.
- Reliability & Edge Cases critic: initial FAIL (P1 annotation/skill artifact writes not transactional and status/link mutations unrecorded; P2 snapshot omissions, blueprint count/limit mismatch, stale fetch race, resize ceiling, diff header misclassification, path normalization). Fixed all listed P1/P2; split annotations into `annotations.rs` + `annotation_mutations.rs` and artifacts into `artifacts.rs` + `artifact_snapshot.rs` to stay under the 450-line cap.
Remaining human gates: commit/push/PR, surface rebuild/install (WSL CLI, Windows CLI, Tauri desktop), and release notes/tag if requested. No agent commits were made.
