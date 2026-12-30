# VERIFY — Planning Watcher and inbuilt implementation flow

Date: 2026-12-29
Pack: `planning-watcher-flow`
Base: main `949de4b` (schema 33 -> 34 additive)
Route: feature-pipeline

## Evidence

- Model tests: `cargo test -p fnscope-model planning_tests` — 4 passed (deterministic
  goal areas, quote validation, progress/coverage percentages, builtin strategies/skills).
- Store tests: `cargo test -p fnscope-store --lib` — 117 passed, including `part19`
  (builtin watcher seeding/delete guard, custom strategy manifest + active selection,
  schema-34 plan goalRefs/dependency error, annotation/change links).
- Server tests: `cargo test -p fnscope-server --lib` — 581 passed (full run) plus the
  planning-watcher regression tests:
  - `planning_watcher_reports_clean_progress_as_info_only`
  - `planning_watcher_flags_uncovered_area_and_stale_plan`
  - `planning_watcher_llm_findings_are_clamped_to_info`
  - `flow_watcher_checks_unlinked_changes_tasks_annotations_and_patches`
  - `flow_watcher_flags_in_progress_patch_without_work`
  - `flow_watcher_accepts_links_to_any_stored_plan`
  - `goal_skill_plan_routes_round_trip_and_map_errors` (goal areas, goalRefs
    validation, `/api/strategies`, atomic goal-state strategy selection).
- Agent tests: task-link parse/serialize round-trip in `controller::tasks::tests`.
- UI: `bash ui/build.sh`, `node ui/scripts/check-ui.mjs` (`UI_CHECK_OK`), `node --test
  ui/scripts/test-lib.mjs` — 252 passed.
- Canonical simulation: `bash docs/features/planning-watcher-flow/simulate.sh` ->
  `POST_SIM_OK`.
- Gates: `cargo fmt --all -- --check`, `bash scripts/check-modularity.sh` ->
  `MODULARITY_OK`, `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Drift check: `.reports/planning-watcher-flow-drift.md`; P1 findings fixed (planning
  watcher LLM findings clamped to info; flow links validated against all stored plans).
- E2E discovery fix: the MCP/catalog `plan.upsert` schema now advertises `goalRefs`
  (extracted to `agent/catalog_plan.rs`), so OpenCode turns can save quoted patches;
  regression test `catalog_plan_upsert_advertises_goal_refs` passes.

## Surface delivery

- Browser bundle built from this branch; CLI (Windows + WSL) and Tauri desktop will be
  rebuilt/reinstalled from the merged commit and `scripts/check-surfaces.sh` verified;
  browser demo runs against the installed desktop server on the new UI stamp.

## 2026-12-30 — done-patch Blueprint traceability

- Store: `save_plan` requires stored `schemaIds` or `draftIds` for `done` patches when the
  project has any stored schema/draft; planned/in_progress and empty-store done patches
  remain valid; unknown IDs now point to `blueprint.listSchemas` / `blueprint.listDrafts`.
- Server: `builtin-flow` adds `patches-no-blueprint-links` warning backstop; catalog
  `plan.upsert`, goal tool spec, guidance, default skill, strategies, skill cookbooks and
  seeded watcher instructions teach attaching or rescanning/backfilling blueprint links
  before close.
- Tests: `fnscope-store` `part20` (planned/in_progress/done rules, empty-store exemption,
  unknown ids, valid links), `fnscope-server` `plan_traceability_tests` (tool execution +
  catalog/guidance/skill/strategy copy), `tests_traceability` (flow warning clears with
  links), HTTP `part24` (400 route error).
- Gates: `cargo fmt --all -- --check` pass; `cargo test -p fnscope-store -- --test-threads=1`
  → 119 passed; `cargo test -p fnscope-model -- --test-threads=1` → 38 passed;
  `cargo test -p fnscope-server -- --test-threads=1` → 587 passed;
  `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 774 files, 59 debt entries`.
