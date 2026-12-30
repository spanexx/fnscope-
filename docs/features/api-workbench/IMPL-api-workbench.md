# IMPL — API workbench

## Files added
Store:
- `crates/fnscope-store/src/api_workbench_types.rs` — public serde shapes
  (`ApiRequestSpec`, `ApiEndpoint`, `ApiScenario`, `ScenarioStep`, `ApiAssertion`,
  `ScenarioCapture`, `AuthProfile::masked`).
- `crates/fnscope-store/src/store/api_workbench.rs` — CRUD keyed by canonical root.
- `crates/fnscope-store/src/store/schema.sql` — three additive tables.
- `crates/fnscope-store/src/lib.rs` — `STORE_SCHEMA_VERSION = 33`, types re-export.

Server (`crates/fnscope-server/src/routes/api_workbench/`):
- `mod.rs` — module exports + scope/profile helpers.
- `crud.rs` — endpoints, scenarios, auth handlers (masking, validation).
- `engine.rs` — variable substitution, URL resolution, auth injection, ureq send.
- `assertions.rs` — dot path, assertions, captures.
- `scenario.rs` — sequential scenario runner and report shapes.
- `load.rs` — thread-pool virtual-user simulation, percentiles, verdict.
- `runner.rs` — send / scenario run / load / capabilities handlers.

Routing:
- `crates/fnscope-server/src/routes/mod.rs` — `mod api_workbench;` re-export.
- `crates/fnscope-server/src/routing.rs` — additive scoped routes.

UI (`ui/src/apiworkbench/`):
- `types.ts`, `client.ts`, `ui.tsx` — shared types, fetch client, badges/helpers.
- `ApiWorkbench.tsx` — overlay shell, loads data, owns state/history/variables.
- `EndpointsTab.tsx`, `ResponseView.tsx` — builder + response tabs.
- `ScenariosTab.tsx`, `ScenarioStepCard.tsx`, `ScenarioReportPanel.tsx`.
- `LoadTab.tsx` — load simulation config + results chart/verdict.
- `HistoryTab.tsx`, `AuthDialog.tsx`, `VariablesPanel.tsx`, `index.ts`.
- `ui/src/components/TopBar.tsx` — `API workbench` button and overlay mount.

## Phases
1. Store model + additive tables + CRUD.
2. Server engine: substitution, auth, send, assertions/captures, scenario runner.
3. Load simulator with caps, percentiles, buckets, verdict.
4. Server routes wired under `/api/scopes/{id}/api`.
5. UI overlay: endpoints, scenarios, load, history, auth, variables.
6. Browser lane: hospitality mock API, pass/fail/auth/load scenarios, screenshots.
7. Tests, gates, docs, film.

## Second slice — assistant full power, context, modern playground, motion
Files added:
- `crates/fnscope-server/src/agent/tools/api_workbench.rs` — 11 `api.*` tool handlers (10 in second slice; `api.runStep` added in third).
- `crates/fnscope-server/src/agent/tools/api_workbench_args.rs` — shared scenario/endpoint argument parsing and capture/assertion validation.
- `crates/fnscope-server/src/agent/tools/api_workbench_specs.rs` — catalog schemas + mutating classifier.
- `crates/fnscope-server/src/agent/tools/api_workbench_tests.rs` — tool + context tests.
- `crates/fnscope-server/src/assistant_context/workbench.rs` — saved workbench context section (fallback when no live context).
- `ui/src/apiworkbench/contextBridge.ts` — compact live workbench index + selection store.
- `ui/src/apiworkbench/WorkbenchHeader.tsx` — flat plan header, icon-only actions.
- `ui/src/apiworkbench/WorkbenchTabs.tsx`, `resizable.tsx`, `LiveOperatorReply.tsx` — icon rail tabs, resizable sidebars, HUD reply/thread (third slice; embedded `WorkbenchAssistant.tsx` was removed and never ships).
Files changed:
- `agent/tools/mod.rs`, `agent/catalog.rs`, `agent/run/mod.rs`, `agent/opencode.rs`,
  `agent/permission.rs` (via classifier), `assistant.rs`, `assistant_context/*`,
  `lib.rs`, `scripts/modularity-debt.txt` (tightened AssistantProvider ceiling).
- `ui/src/apiworkbench/*` (modern styling, icon-only actions, drag/reorder/minimize,
  response tab, running/result animations), `ui/src/input.css` (`api-*` modern
  classes + motion keyframes), `ui/src/assistant/AssistantProvider.tsx`
  (`workbenchContext` payload), `LiveOperatorHud.tsx` z-index above overlay,
  `ui/src/types/assistant.ts`.
- `ui/dist/*` rebuilt.

## Trade-offs
- Scenario steps run sequentially (simplicity/determinism) rather than in parallel.
- Secrets are stored in local SQLite (local-first store) and masked from all HTTP
  responses; OS keyring is a follow-up.
- Load workers are OS threads (ureq is blocking) capped at 256 to keep the local
  server predictable.
- Assistant tool registration is no longer deferred: the catalog registers all 11
  `api.*` tools through `agent/tools/api_workbench.rs` and the mutating classifier.

## Third slice - Live Operator visibility, lean context, tool guards
Files added:
- `ui/src/assistant/LiveOperatorReply.tsx` - HUD reply card, thread, chips, dismiss/full controls.
Files changed:
- `ui/src/assistant/LiveOperatorHud.tsx` - uses HudReplySurface; reply badge; no 6 s reply timer;
  collapse keeps the reply accessible via badge.
- `ui/src/assistant/hud.ts` - `hudThreadTurns`, `hudReplyPreview` pure helpers.
- `ui/src/apiworkbench/ApiWorkbench.tsx` - data-api-workbench root marker while mounted.
- `ui/src/input.css` - raised assistant drawer above workbench when workbench open.
- `ui/src/apiworkbench/contextBridge.ts` + tab components - compact index + selection/draft store.
- `crates/fnscope-server/src/assistant_context/assemble.rs` - live context suppresses saved summary.
- `crates/fnscope-server/src/agent/tools/api_workbench*.rs` - capture/assertion validation,
  duplicate-name create guard, listWorkbench filters, runStep.
- `ui/scripts/test-lib.mjs` - pure helper tests + HUD reply/drawer source assertions.

## Delivery note - Detached workspace and bounded rail sections (2026-12-30)

- `ui/src/state/panelRecovery.ts`: `API_WORKSPACE_LABEL`, `parseApiWorkspaceWindow`,
  `API_WORKSPACE` parse `?workspace=api&scope=...&label=...`.
- `ui/src/platform/desktop.ts`: `createPanelWindow` accepts `PanelWindowSize` (default
  520×720 preserved); App opens `/` with `workspace=api` at 1280×860 (min 900×600), focuses an
  existing `fnscope-panel-api-workbench` window, and falls back to the overlay when not on desktop
  or when native creation fails. App owns `apiOpen` and renders the overlay fallback; TopBar
  delegates via `onOpenApiWorkbench`; the standalone App branch renders `ApiWorkbench` only.
- `ui/src/apiworkbench/railScroll.ts` + `RailScroll` in `ui.tsx` bound API rails with hidden
  scrollbars and animated directional hints. `EndpointsTab` bounds Routes/Scenarios/Variables;
  `ScenariosTab` bounds the scenario list and Variables; the outer rail hides its scrollbar.
- `ui/src/state/errors.ts` extracts `errorMessage`/`isAbortError` from App to keep the App line
  ratchet below its ceiling (`scripts/modularity-debt.txt` tightened 3473 → 3471).
- `ui/scripts/test-lib.mjs`: pure URL/scroll-edge tests plus source invariants.
- Verification: `npm --prefix ui test` → 258 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`;
  `MODULARITY_OK` (782 files, 59 debt entries).

## Delivery note - Load simulation restyle (2026-12-30)

- `ui/src/apiworkbench/LoadTab.tsx`: `useResizableColumns({ leftDefault: 360, leftMin: 300,
  leftMax: 520 })`; grouped header/target-request/load-profile/target-summary cards; labelled
  full-width amber `Run load simulation` button with spinner; centred empty report state. All
  existing `data-load-*` hooks and payload behavior preserved.
- `ui/scripts/test-lib.mjs`: source test for grouped sections, left minimum, labelled button and
  empty state.
- Verification: `npm --prefix ui test` → 259 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`.

## Delivery note - Status-bar API workspace entry and title-bar polish (2026-12-30)

- `ui/src/apiworkbench/workspaceWindow.tsx`: `useApiWorkspace` + `ApiWorkspaceControl` own the
  far-right `Waypoints` icon + `API workspace` status-bar button and portal the overlay fallback
  to `document.body`; App no longer owns API workspace state (kept at 3470 lines, manifest
  tightened 3471 → 3470).
- `ui/src/components/ProvenanceStrip.tsx`: renders `<ApiWorkspaceControl scope={scope} />` last.
- `ui/src/components/TopBar.tsx`: API workbench button/overlay removed; title bar regroups into
  brand/scope, breadcrumb, and right actions (`ViewSwitcher`, flat New project/Workspace toolbar
  buttons, bordered icon tool cluster for folder/terminal/assistant/theme, native window
  controls); `input.css` title-bar gradient/hairline/inset highlight. `TopBar` is back under
  450 lines; App stays under its ceiling.
- Verification: `npm --prefix ui test` → 259 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`;
  `MODULARITY_OK` (782 files, 59 debt entries).
