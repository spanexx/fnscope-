# IMPL — assistant UI upgrade + Blueprint Issues modal

Route: feature pipeline (locked GRILL), isolated worktree `fnscope-worktrees/fnscope/feature-assistant-ui-upgrade`,
branch `feature/assistant-ui-upgrade`, base `main` `566f4b7`.

## Phase 0 — docs and pure helpers

- Feature pack (this directory), ADR `docs/decisions/0010-assistant-ui-upgrade.md`, contract §59,
  drift entry for any doc-vs-code gap found while implementing.
- Add pure helpers first with tests in `ui/scripts/test-lib.mjs`:
  `ui/src/assistant/streamFormat.ts`, `ui/src/assistant/header.ts`,
  `ui/src/lib/blueprintInspect.ts`.

## Phase 1 — backend inspection model and anchored agent annotations

1. `crates/fnscope-model/src/lib.rs`: `AnnotationAnchor`, `AnnotationLineRange`; additive
   `anchor` + `author_kind` on `Annotation`; `BlueprintInspection` + `BlueprintIssue`.
2. `crates/fnscope-store/src/lib.rs`: schema 30 adds `author_kind` + `anchor_json` to
   `annotations` (ALTER TABLE when missing, backfill `author_kind = author`), allow target kind
   `project`, persist/read anchor + authorKind in create/list/get/update paths.
3. `crates/fnscope-core/src/blueprint_inspect.rs`: `inspect_blueprint(snapshot, unreviewed,
   active_annotations) -> BlueprintInspection` with exactly five check families and deterministic
   patches for `draft-edge-dangling` and `schema-relation-dangling`; unit tests.
4. `crates/fnscope-server/src/agent/tools/blueprint.rs`: `InspectBlueprintTool`
   (`workspace.inspectBlueprint`); catalog/filter/plan/annotation-turn entries,
   `code_manifest` signature, `run/mod.rs` registration, guidance lines.
5. `crates/fnscope-server/src/lib.rs` + `annotations.rs`: routes
   `POST /api/scopes/{id}/blueprint/inspect`, `.../inspect/fix`, `.../inspect/annotations`
   (inspector helpers live in a dedicated `crates/fnscope-server/src/blueprint_inspect.rs`
   module to keep `lib.rs` thin). Fix route merges selected repairs server-side; annotation
   route creates only via `create_annotation_note` and dedupes active issues.
6. `crates/fnscope-server/src/watchers.rs`: `run_checks` maps the shared inspect builder issues
   to `WatcherFinding` so watcher checks and modal issues cannot drift.
7. `crates/fnscope-server/src/agent/opencode.rs`: enrich native OpenCode tool observations
   (file change/shell/search JSON), native tool labels, and tests.
8. `crates/fnscope-server/src/agent/tools/goal.rs` + catalog: `annotation.note` accepts
   `anchor`/afterStep/field/lineRange.

## Phase 2 — UI data plumbing

1. `ui/src/lib/types.ts` + `ui/src/lib/annotations.ts`: additive `AnnotationAnchor` /
   `authorKind` fields; `ui/src/lib/blueprintInspect.ts` normalizer.
2. `ui/src/api.ts`: `fetchBlueprintInspect`, `applyBlueprintInspectFixes`,
   `createBlueprintInspectAnnotations`, `refreshWorkspace` usage; tests for URLs/normalizers.
3. `ui/src/assistant/AssistantProvider.tsx`: inspection state (`inspection`, `inspecting`,
   `inspectionError`, `runInspection`, `fixInspectionIssues`, `annotateInspectionIssues`,
   `dismissedIssueIds`, `dismissIssue`, `saveToolMode`), keep existing blueprint/check API.

## Phase 3 — UI components

1. `ui/src/assistant/streamFormat.ts` + stream renderer in `AssistantPanel.tsx`:
   quiet rows, durations, collapsible group summaries, grouped file edit cards with token-level
   diffs, grep/search rows, failed shell `Exit N`, test runner cards, quiet thought rows.
2. `ui/src/assistant/BlueprintIssuesModal.tsx`: focus-trapped, busy-guarded modal with tabs,
   auto-fix section, needs-review/annotation section, sticky footer.
3. `ui/src/assistant/AssistantPanel.tsx`: new header + consolidated pill popover + flattened
   Blueprint strip, centered `.assistant-col`, jump-to-bottom button, responsive rail vs sticker
   bar, bottom live status strip (`LiveStatusStrip.tsx`), side rail (`AssistantSideRail.tsx`).
4. `ui/src/assistant/AssistantComposer.tsx`: compact resize handle, tight context row and
   matte amber send button; keep HUD/export/cancel behavior.
5. `ui/src/assistant/stickerPlacement.ts` / `TasksSticker.tsx` / `WatcherSticker.tsx`: inline
   stickers render in the panel's sticker bar; edge placement unchanged; update tests.
6. `ui/src/App.tsx`: pass panel mode/dock/invoke/live-operator/watcher callbacks to the panel;
   Ctrl+B moves the assistant to background; no view/snapshot changes.
7. `ui/src/input.css`: assistant container/column/rail/sticker-bar CSS with existing tokens;
   reduced-motion preserved.

## Phase 4 — docs, gates, surfaces

- Update contract §59, drift log, `docs/features/assistant-ui-upgrade/VERIFY-assistant-ui-upgrade.md`
  with real gate output.
- Gates: `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`,
  `bash scripts/check-culture.sh`, `cargo fmt --all -- --check`, targeted cargo tests then
  `cargo test --workspace`, `bash scripts/check-surfaces.sh` after rebuilding/installing all
  surfaces (browser bundle, WSL CLI, Windows CLI, Tauri desktop) and visual check at docked
  ~520px and detached ~1440px plus modal open/fix/annotate/close.

## Delivery notes (decisions discovered mid-flight)

- **Centered column uses `62cqw`, not `62%`.** A percentage `max-width` resolved against the
  main column beside the 236px rail (shrinking the readable column), so the container query uses
  `max-width: 62cqw` of `#fnscope-assistant-panel`; at 1126px the column is ~698px, at 1440px
  ~892px, with a 520px floor.
- **No-fn header label is the project only.** `assistantHeaderLabel(null, 'Hospitality')`
  returns target `Hospitality`, empty project part and full `Hospitality` instead of the
  duplicate `project · project`.
- **Docked open panels use the sticker bar too.** App passes inline stickers for docked-open
  panels so TASKS/WATCHERS sit in the panel's sticker bar instead of overlaying canvas cards;
  edge stickers remain only while the docked panel is closed. Wide panels hide the bar and
  render the side rail.
- **Dock action is disabled while docked.** The popover Dock button is only actionable for
  floating panels.
- **Modal selection memory.** Opening resets selections; a later re-check/fix only adds new
  auto-fixable issues to the fix selection so queued annotations are not discarded.
- **Code Mode description budget.** Adding `workspace.inspectBlueprint` to the signature index
  required trimming `CALL_RULES` copy so both build and plan descriptions stay under 6000 chars.
- **CLI compact list budget.** The new tool line pushed `fnscope tool list` over its 3000-char
  budget, so `SUMMARY_MAX` moved from 21 to 20 (the budget and its test are unchanged).
- **2026-12-30 — status strip dedupe.** `LiveStatusStrip` now carries only the live status,
  `Move to background`, and `CTRL B`; the duplicated `invoke: {mode}` and Live Operator controls
  were removed from the assistant panel and their props dropped from `AssistantPanel`/`App`.
  Verification: `npm --prefix ui test` (253 pass), `npm --prefix ui run check`, `bash ui/build.sh`.

## Risks

- `opencode.rs` is large; changes stay in small pure helpers with unit tests.
- Annotation schema migration must be idempotent; test reopening an old store.
- The modal must never close mid-batch or mutate resolved/dismissed rows (D-76).
- Two dangling issues on one draft must merge fixes server-side, never overwrite in sequence.

## 2026-12-30 — assistant side rail bounds and enabled-only watchers

- Added pure `ui/src/assistant/sideRail.ts` (`watcherRailSummary`, `scrollEdges`) and unit
  coverage in `ui/scripts/test-lib.mjs`; extended the assistant UI upgrade source invariants.
- `AssistantSideRail.tsx` now gives Tasks/Watchers/Blueprint State bounded max heights with an
  internal `RailScroll` scroller (hidden scrollbar, directional animated arrow hint gated by
  `motion-reduce`), pins the Blueprint inspect action outside the scroller, filters the
  Watchers list to enabled rows while keeping `{enabled}/{total}`, and shows the clickable
  `{N} off · open Watchers to enable` hint. `ui/dist` rebuilt.
- Verification: `npm --prefix ui test` (254 pass), `npm --prefix ui run check`
  (`UI_CHECK_OK (295 source files)`), `bash ui/build.sh`, `bash scripts/check-culture.sh`
  (`CULTURE_OK`), `bash scripts/check-modularity.sh` (`MODULARITY_OK`).

### 2027-01-01 — resizable assistant side rail (D-142)

- Added `assistant/AssistantRailResizer.tsx` (`useAssistantRailWidth` + separator) over shared
  `components/useResizableWidth.ts`/`components/ResizableSeparator.tsx`: the wide left rail is
  drag-resizable 200–420px (`data-assistant-rail-resizer`) with pointer capture,
  ArrowLeft/ArrowRight 24px steps, double-click reset to 236px, 280px viewport reserve and
  guarded localStorage key `fnscope.assistantSideRailWidth`.
- `AssistantSideRail.tsx` (446 lines, under the 450 cap) keeps `data-assistant-rail`,
  `aria-label="Assistant side rail"`, `w-[236px]`, the Tasks/Subagents/Watchers/Blueprint markers
  and all `RailScroll` bounded scrollers; it adds an inline width/max-width override and renders
  `AssistantRailResizer` beside the aside inside the existing wide flex row without touching
  `AssistantPanel.tsx`.
- Source/unit assertions added in `ui/scripts/test-lib.mjs`; orchestrator verifies UI tests,
  build, modularity/culture and surface gates.

## 2027-01-01 — assistant nested scroll chaining

- Removed `overscroll-contain` from every nested scroller in the Assistant thread/panel:
  `CodeRunCard.tsx` (input/result/logs/raw JSON), `AssistantStream.tsx` (thought detail,
  permission preview, terminal digest/tail), `ShellLiveTail.tsx` (final + live tails),
  `StreamFileCards.tsx` (unified diff), `OrchestratorCards.tsx` (tool observation output),
  `LiveOperatorParts.tsx` (HUD live tasks), `LiveOperatorReply.tsx` (thread + tasks dropdown),
  `LiveOperatorHud.tsx` (expanded content), `TasksSticker.tsx` (task list),
  `AssistantHeader.tsx` (sessions list) and `AssistantSideRail.tsx` (rail + `RailScroll`).
  Browser-default `overscroll-behavior: auto` now chains wheel/trackpad scrolling to the parent
  thread at each block's edge, while short/non-overflowing blocks keep plain `overflow-auto`.
- Audited `ui/src/input.css` and shared viewers (`CodeBlock.tsx`, `FileMarkdownPreview.tsx`,
  `JsonExplorer.tsx`): none sets a global overscroll barrier; no `onWheel`/`wheel` listeners or
  scroll-handler `preventDefault`/`stopPropagation` were found in `ui/src/assistant/**`, and the
  thread/step blocks add no focus trap (only the existing Blueprint Issues modal uses
  `useFocusTrap`).
- Intentionally retained: `BlueprintIssuesModal.tsx` body keeps `overscroll-contain` as the
  modal overlay exception so scrolling its issue list never moves the panel behind the dialog.
- Added focused source/render assertions in `ui/scripts/test-lib.mjs`
  (`assistant nested scroll blocks chain wheel scrolling to the thread` plus a `CodeRunCard`
  render class check). Full gates and surface verification are pending the orchestrator.
