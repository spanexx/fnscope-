# IMPL — Planning Watcher and inbuilt implementation flow

Pack: `planning-watcher-flow`
Route: feature-pipeline
PRD-TRD: `docs/features/planning-watcher-flow/PRD-TRD-planning-watcher-flow.md`

## Phase 1 — Model and task links
- [x] Add `GoalArea`/`GoalRef`, goal area extraction/validation, progress helper and
  `ExecutionStrategy` builtins; add builtin strategy skills.
- [x] Extend `PlanPatch.goalRefs`, `Annotation.planId/patchId`,
  `ChangeBlueprint.planId/patchId/strategyId`, `GoalState.activeStrategyId`.
- [x] Extend `TaskItem` and `todo_write` schema/parser with optional planId/patchId/
  goalRef; update OpenCode mapping.
- [x] Unit tests in `fnscope-model` and `fnscope-agent`.

## Phase 2 — Schema 34 and store
- [x] Migration 34 additive columns + schema.sql columns; bump schema version.
- [x] Plans save/load goalRefs + validation + actionable dependency error.
- [x] Annotations load/save/create links; Change Blueprint create/load links.
- [x] Goal state active strategy load/write/validation; strategy catalog loader.
- [x] Watcher builtin profiles seeding, view flag, delete guard; latest project tasks.
- [x] Store tests for each above.

## Phase 3 — Agent tools, HTTP routes and prompts
- [x] `goal.get` areas, `plan.upsert` goalRefs schema, `strategy.list/get/select`,
  annotation note link params and change tools.
- [x] Catalog/permission/opencode mutability/code manifest/guidance updates.
- [x] Goal-state routes activeStrategyId; goal detail areas; `GET /api/strategies`.
- [x] Change Blueprint preview accepts links.
- [x] Server tests.

## Phase 4 — Watcher checks
- [x] `builtin-planning` deterministic checks + info progress/coverage + standards/novel
  instructions.
- [x] `builtin-flow` deterministic implementation-flow compliance checks.
- [x] Tests proving nudge/halt/info-only and builtin seeding.

## Phase 5 — UI
- [x] Goal/plan types, normalizers, strategy selector, progress/coverage and goal quote
  display; annotations/change fields tolerated; watcher builtin badge.
- [x] UI tests + build.

## Phase 6 — Docs, sims, drift, surfaces
- [x] Contract §63; drift check; post-impl sim; reconcile pre-impl into canonical sim.
- [x] Full rust tests, UI tests/check, culture/modularity gates, surfaces rebuild and
  browser demo.

## Delivery notes

- **2026-12-30 — done-patch Blueprint traceability (drift D-113).** `save_plan` now rejects
  `status: "done"` patches with empty `schemaIds`/`draftIds` when the project has stored
  schemas/drafts, with an actionable error naming both fields and
  `blueprint.listSchemas` / `blueprint.listDrafts`; `planned`/`in_progress` patches and
  empty-store projects stay allowed (no new opt-out field; locked `PlanPatch` shape
  unchanged). `builtin-flow` gained the `patches-no-blueprint-links` backstop warning and
  catalog/guidance/skills/watcher instructions teach rescan/backfill before close.
  Verification: `cargo fmt --all -- --check`; `cargo test -p fnscope-store -- --test-threads=1`
  → 119 passed; `cargo test -p fnscope-model -- --test-threads=1` → 38 passed;
  `cargo test -p fnscope-server -- --test-threads=1` → 587 passed; `bash scripts/check-modularity.sh`
  → `MODULARITY_OK` (774 files, 59 debt entries).
