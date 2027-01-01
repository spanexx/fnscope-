# IMPL Ã¢â‚¬â€ Source Control module

Pack: `source-control`
Worktree: `feature/source-control`
Contract: `docs/contract/rust-api.md` Ã‚Â§61

## Wave 1 Ã¢â‚¬â€ Behavior-preserving extraction

- [x] Store: create `crates/fnscope-store/src/store/source_control/` with
      `mod.rs` facade, `graph_changes.rs`, `graph_diff.rs`, `graph_write.rs`,
      `change_blueprints.rs`, `types.rs`; move ledger types out of
      `models_graph.rs`; update `store/mod.rs` and crate exports; move existing
      store tests unchanged.
- [x] Server: create `crates/fnscope-server/src/source_control/` with
      `mod.rs`, `blueprints.rs` (from `src/changes.rs`), `changes_routes.rs`
      (from `routes/changes_routes.rs`), update `lib.rs`, `routes/mod.rs`,
      `routing.rs` and in-repo callers; keep routes and JSON identical.
- [x] UI: create `ui/src/source-control/` with `changeFeed.ts`,
      `changeBlueprints.ts`, `ChangeDiffPopover.tsx`,
      `ChangeBlueprintsPanel.tsx` (+ split under 450 lines), `index.ts`;
      leave thin compatibility re-exports at old paths; update imports.
- [x] Debt ratchet: remove `ui/src/annotations/ChangeBlueprintsPanel.tsx 464`
      once its replacement is split under the cap; do not add debt entries.
- [x] Verify wave 1: focused store/server tests, UI tests/check, culture and
      modularity.

## Wave 2 Ã¢â‚¬â€ Additive artifact events

- [x] Store schema 32 `source_control_artifacts` (+ index, forget cleanup,
      newest 200 retention) and `SourceControlArtifactChange` type/helpers.
- [x] Record artifact mutations in store methods for project blueprint,
      schema, draft, goal, skill, annotation and change blueprint; build
      compact before/after `diff_text` and subtitle.
- [x] Server unified route `GET /api/scopes/{id}/source-control` and review
      route `POST /api/scopes/{id}/source-control/review`; add route tests.
- [x] UI API normalize helpers and pure `sourceControlModel.ts` grouping
      (changed files from graph rows + artifacts).

## Wave 3 Ã¢â‚¬â€ UI deliverables

- [x] `ProvenanceStrip` trigger + App state/fetch/open/focus wiring.
- [x] `SourceControlDrawer` overlay with header, tabs, grouped list, diff
      viewer, footer; backdrop/Esc/X close; focus item from popover.
- [x] Redesign `ChangeDiffPopover`: scroll container (y/x auto, visible slim
      scrollbar, bottom fade), Split/Unified toggle, line-number gutter,
      red/green bars, footer `Open in Source Control Ã¢â€ â€™` and hunk status.
- [x] UI tests in `ui/scripts/test-lib.mjs` for model helpers, scroll/layout
      invariants, drawer trigger and source checks.

## Wave 4 Ã¢â‚¬â€ Verification and close

- [x] Add contract Ã‚Â§61, docs drift/ledger, VERIFY file, browser HKCs.
- [x] Gates: `cargo fmt --all -- --check`, `cargo test --workspace`,
      `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`,
      `bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh`.
- [x] Browser lane with fresh DB: open drawer, assert changed blueprint/file
      groups, open popover, scroll diff vertically/horizontally, Open in Source
      Control, close paths, clean console/network.
- [x] Critics (2-3 read-only) recorded; no P0/fixable P1 open; report surface
      rebuild/install follow-up and human gates without committing.

## Delivery notes

- **2026-12-30 — icon-only status-bar trigger.** `SourceControlTrigger` now renders only the
  `GitBranch` icon; the pending count moved into its `aria-label`/`title` and the visible
  label and count badge were removed. Verification: `npm --prefix ui test` (253 pass),
  `npm --prefix ui run check`, `bash ui/build.sh`.
- **2027-01-01 — Source Control drawer workspace redesign.** Near-full-width resizable drawer
  (`92vw` default, up to `98vw`), `DiffViewer` `fill` workspace occupying remaining width and
  height, hidden native horizontal scrollbar with overlay scroll chevrons, search across
  blueprints/files, collapsible section headers, clickable History rows revealing the matching
  artifact or changed file, and `pendingApproval` goal-proposal chips that suppress
  `Mark reviewed`. Verified by UI tests and local/CI gate recorded after integration.
