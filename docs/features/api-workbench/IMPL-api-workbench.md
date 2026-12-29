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

## Trade-offs
- Scenario steps run sequentially (simplicity/determinism) rather than in parallel.
- Secrets are stored in local SQLite (local-first store) and masked from all HTTP
  responses; OS keyring is a follow-up.
- Load workers are OS threads (ureq is blocking) capped at 256 to keep the local
  server predictable.
- Assistant tool registration is deferred: adding tools requires touching three
  debt-ceilinged catalog/permission/model files; routes and UI are the contract
  surface for this slice.
