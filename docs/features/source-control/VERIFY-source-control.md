# VERIFY â€” Source Control module, status-bar drawer and scrollable diff popover

Pack: `source-control`
Date: 2026-12-28
Worktree branch: `feature/source-control`
GRILL: `docs/features/source-control/GRILL-source-control.txt`
PRD-TRD: `docs/features/source-control/PRD-TRD-source-control.md`
Contract: `docs/contract/rust-api.md` Â§61

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test -p fnscope-store --lib -- --test-threads=1` | 113 passed, 0 failed (includes `source_control_records_blueprint_schema_and_draft_artifacts_and_reviews_them`) |
| `cargo test -p fnscope-server --lib source_control_route -- --test-threads=1` | 1 passed, 0 failed (`source_control_route_lists_artifacts_and_reviews_them`) |
| `cargo test --workspace -- --test-threads=1` | 524 server + full suites; 4 pre-existing environment failures (`runner::node` Node 20 vs 22+, Rust 5 s rustc timeout) recorded in goal ledger, not related to source control |
| `npm --prefix ui test` | 247 passed, 0 failed (4 new source-control/diff/editor tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (269 source files)` |
| `bash ui/build.sh` equivalent (tailwind + esbuild + stamp) | `dist/app.js` built from Windows esbuild with quoted `"production"` define; stamp `1fcd5b879031261d` |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-modularity.sh` | `MODULARITY_OK: scanned 674 files, 60 debt entries` |

## Wave 1 â€” behavior-preserving extraction

- Store moved to `crates/fnscope-store/src/store/source_control/`:
  `graph_changes.rs`, `graph_diff.rs`, `graph_write.rs`, `change_blueprints.rs`,
  `types.rs`, `artifacts.rs`, `mod.rs`; `GraphChangeEvent`, `GraphFunctionChange`
  and `GraphChangeSummary` moved out of `models_graph.rs` and re-exported at the
  crate root with identical names/fields. Existing `Store` method signatures
  unchanged. `store/mod.rs` and `lib.rs` re-export the facade.
- Server moved to `crates/fnscope-server/src/source_control/`: `blueprints.rs`
  (from `changes.rs`), `changes_routes.rs` (from `routes/changes_routes.rs`),
  `routes.rs` (additive unified view), `mod.rs`; routing calls the module
  explicitly. `rescan.rs` and `watcher.rs` remain separate and reach the ledger
  through `Store::upsert_graph_from`.
- UI moved to `ui/src/source-control/`: `changeFeed.ts`, `changeBlueprints.ts`,
  `ChangeDiffPopover.tsx`, `ChangeBlueprintsPanel.tsx` (split with
  `ChangeBlueprintCard.tsx` under the 450-line cap), plus compatibility shims at
  the old paths (`blueprints/changeFeed.ts`, `blueprints/changeBlueprints.ts`,
  `components/ChangeDiffPopover.tsx`, `annotations/ChangeBlueprintsPanel.tsx`).
- Modularity debt: removed `ui/src/annotations/ChangeBlueprintsPanel.tsx 464`,
  tightened `ui/src/App.tsx` 3510 -> 3509 and `ui/src/views/NodeView.tsx` 1440 ->
  1436; no new debt entries.

## Wave 2 â€” additive artifact events

- Schema 32 adds `source_control_artifacts` and
  `(project_id, created_at)` index, deleted by `forget`, newest 200 retained.
- `SourceControlArtifactChange`, `list_source_control_artifacts`,
  `mark_source_control_artifacts_reviewed` added.
- Mutations in project blueprint, Change Blueprint, schema, draft, goal, skill
  and annotation store methods record one artifact row in the same transaction
  with bounded before/after diff and subtitle (`field added`, `step added`,
  `created`, ...). Store test proves blueprint/schema/draft rows, the
  `field added` subtitle, review stamping and forget cleanup.
- Additive route `GET /api/scopes/{id}/source-control` returns events, changes,
  artifacts and counts; `POST /api/scopes/{id}/source-control/review` reviews
  artifact/function rows. Server test proves both routes and review.

## Wave 3 â€” UI deliverables

- Bottom status bar `SourceControlTrigger` (branch icon, `Source Control`, count
  badge, `data-source-control-trigger`) lives in `ProvenanceStrip`; App uses
  `useSourceControlHost`/`SourceControlHost`.
- Overlay drawer `SourceControlDrawer` has right-side panel over a dim backdrop,
  header `Source Control` + `<N> changed`, X, tabs `Changes`/`History`,
  `CHANGED BLUEPRINTS` and `CHANGED FILES` groups with A/M/D badges/subtitles,
  scrollable diff viewer, type chip and quiet footer.
- `ChangeDiffPopover` now has bounded vertical/horizontal scroll
  (`overflow-y-auto`, `overflow-x-auto`, slim scrollbar, bottom fade),
  `Split | Unified` toggle, line-number gutter, red/green bars, footer
  `Mark reviewed`, `Clear all`, `Open in Source Control` and
  `Scrollable Â· 1 of N hunk(s)`.

## Browser evidence (fresh tab, fresh temp DB, server 4325, ui_hash 1fcd5b879031261d)

- `fnscope open tests/fixtures/sample_app --no-watch --port 4325` with mock LLM
  on 4399; `/api/health` ok, `/api/scopes` default scope.
- Created `Schema Â· Order` and `Draft Â· process_order` via HTTP; asset rows
  returned by unified route. Edited `src/study/grading.ts` inside the function
  (28 lines + a 190-char line) â†’ ledger event revision 2/3 (`formatted`).
- Status bar shows `Source Control` with count; clicking opens drawer. Drawer
  rendered header `Source Control / 10 changed Â· Default`, tabs `changes` and
  `history`; 2 `CHANGED BLUEPRINTS` rows (`Draft Â· process_order`, `Schema Â·
  Order`) and 8 `CHANGED FILES` rows including `src/study/grading.ts`.
- Selecting file row shows type chip `file change`, title path, 27 diff rows,
  scroll container `overflowY/overflowX = auto/auto`, horizontal overflow
  (scrollWidth 505 > clientWidth 409), quiet footer.
- History tab rendered 3 rows; Escape closed drawer; reopen + backdrop click
  closed; reopen + X closed; reopen + ESC closed (`aria-pressed=false`).
- Node view on `gradeSentenceExercise()` badge `FORMATTED EDITOR`: popover
  showed header `FORMATTED`, `editor Â· formatted`, `Split | Unified`, footer
  `Mark reviewed / Clear all / Open in Source Control / Scrollable Â· 1 of 1 hunk`.
  Diff body `clientHeight=310`, `scrollHeight=1120`, `clientWidth=602`,
  `scrollWidth=1285`; bottom fade present initially, after setting `scrollTop`
  to max (810) and `scrollLeft` to max (683) fade disappeared. Split toggle
  changed `data-diff-view` to `split` and rendered paired rows (119).
  `Open in Source Control` opened drawer focused on `src/study/grading.ts`.
- Drawer resize: real `browser.drag` from `data-source-control-resizer` to the
  left Scope breadcrumb expanded the drawer from 764.39px to 922px and wrote
  `fnscope-source-control-width=922` in localStorage.
- File editor awareness: double-clicking `gradeSentenceExercise()` opened
  `src/study/grading.ts`; header showed `3 unreviewed` + `Accept`, 53
  `.cm-sc-pending-line` decorations, and the Source Control badge count was 10.
  Clicking `Accept` marked the file's rows reviewed via the review route; the
  label became `Accepted`, the Accept button disappeared, `.cm-sc-pending-line`
  became 0 and `.cm-sc-accepted-line` became 53, and the pending badge moved to 9.
- Fresh tab console error list after all actions: `[]`; existing
  `/api/scopes/default/changes` and `/change-blueprints` still return 200,
  unified route returns 2 artifacts and counts. No unintended network failures.

## Critic review and fixes

Two independent read-only critics ran against the tree:

- **Behavior & Experience critic â€” initial FAIL.** P1: Source Control data went stale after
  file edits/reviews and opening the drawer did not refetch; editor Accept cleared the file
  header but not canvas change badges; drawer had no file review action. P2: selection reset
  on background reload, split-view gutter/divider mismatch, resize floor/a11y.
  Fixes: `useSourceControlHost` reloads on open; `useCanvasChangeSync` bridges canvas review
  and Accept into both `fnscope:source-control-reviewed` and
  `fnscope:source-control-changed`; SSE `graph` events dispatch the source-control refresh;
  drawer shows a file-level `Mark reviewed` button; drawer selection resets only on open/focus;
  split view uses one shared grid with side-correct old/new gutters; resize clamps to
  `min(680, innerWidth)..min(1040, innerWidth)`. Focus trap remains a non-blocking P2 follow-up.
- **Reliability & Edge Cases critic â€” initial FAIL.** P1: annotation/skill artifact hooks
  wrote outside a transaction and status/link annotation mutations were unrecorded.
  P2: snapshots omitted constraints/defaults/language/edges; blueprint count vs rows mismatch
  and flattened change limit; stale in-flight fetch race; resize ceiling/window changes;
  diff parser misclassified `---`/`+++` code lines; path normalization mismatch.
  Fixes: annotation and skill writes run in transactions through artifact recording; status
  and link mutations record artifacts; snapshots include constraints/defaults/language/edges;
  counts use artifact rows and returned changes are truncated to limit; reload invalidates
  in-flight tickets before early return; resize clamps to `min(1040, innerWidth)` with a
  resize listener; only exact `--- previous`/`+++ current` headers are metadata; path
  normalization collapses slashes and leading `./` or `/`.
- Store tests re-run after the atomicity fixes: 113 passed (see gate table). UI tests: 247
  passed. Final browser evidence was re-collected on the rebuilt `1fcd5b879031261d` bundle:
  opening `src/study/grading.ts` showed `2 unreviewed` + `Accept` with 46 pending lines and a
  canvas badge; Accept changed the header to `Accepted` (46 accepted lines, 0 pending), removed
  the canvas badge (`[data-change-kind]` list empty), and reduced the status count to 8.
  Opening the drawer showed `9 changed Â· Default`, selecting `src/utils/strings.ts` showed its
  file-level `Mark reviewed` action, drag resize persisted `fnscope-source-control-width=936`,
  and console errors remained `[]`.

## Known follow-up / human gates

- The browser lane ran against a worktree debug binary; the installed WSL CLI,
  Windows CLI and Tauri desktop app still need the surface rebuild/install flow
  (`docs/workflows/surface-checklist.md`) after review/commit. No commit or PR
  was created by the agent (human gate per AGENTS.md).
- Pre-existing workspace test environment failures: WSL Node is 20.20.2 while
  runner tests require Node 22+; three 5 s process timeouts on the shared
  Windows-mounted target. Not introduced by this pack.

## 2027-01-01 — drawer workspace redesign

- Source Control drawer now uses the viewport (92vw default / resize up to 98vw) with a
  `fill` diff pane occupying remaining width and height.
- Diff viewer hides the native horizontal scrollbar and exposes edge scroll chevrons
  (`data-diff-scroll-left`/`right`) only when scrollable; vertical scroll and fade remain.
- Changes view has search (`data-source-control-search`), collapsible section headers
  (`data-source-control-section`), no-results states, and pending-approval chips that hide
  `Mark reviewed` for synthetic goal proposals.
- History rows are buttons (`data-source-control-history-row`) that switch to Changes and
  select/reveal the matching artifact or changed file row.
- Verified by added UI model/source tests and the full local/CI gate (orchestrator records
  final counts after integration).

## 2026-12-30 — icon-only status-bar trigger

- `SourceControlTrigger` now renders only the `GitBranch` icon (`data-source-control-trigger`);
  the visible `Source Control` label and count badge were removed, and the count is exposed in
  `aria-label="Source Control (N changed)"` and `title="Open Source Control · N changed"`.
- Verification: `npm --prefix ui test` → 253 passed, 0 failed (includes SSR assertion that the
  status bar has no visible `Source Control` label or count); `npm --prefix ui run check` →
  `UI_CHECK_OK (294 source files)`; `bash ui/build.sh` → assets rebuilt.
