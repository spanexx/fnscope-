# IMPL: Detachable Implementation Strategy

**Slug:** detachable-implementation-strategy
**Status:** Complete (pending orchestrator gates)
**Date:** 2027-01-01
**Route:** feature-pipeline
**Contract:** `docs/contract/rust-api.md` §64

## Phase Plan

### Phase 1: Model schema, assets and validation
**Build:**
- Add `serde_yaml` workspace dependency and `fnscope-model` dependency.
- Copy exact local anchor and dependent skill assets under
  `crates/fnscope-model/src/skills/<slug>/`.
- Add `planning_manifest.rs` (`StrategyManifest`, routes, validation, default, status
  types, outcomes, parse/render) and `planning_bundled_skills.rs` (assets, parsing,
  records, referenced dependency set).
- Extend `SkillRecord.archived`, `ExecutionStrategy` routes/supporting/source,
  `GoalContext` strategy/manifest, builtin skill resolution to 20 records, and update
  `planning_strategies.rs` to use local bodies and default manifest routes.
- Add model tests for strict validation, default manifest, byte/body equality and
  dependency resolution.

**Verify:**
- [ ] `cargo test -p fnscope-model` (orchestrator gate)
- [ ] `planning_tests` cover manifest validation and bundled asset equality.

**Blocked by:** nothing.

### Phase 2: Store manifest, archive lifecycle and plan routing
**Build:**
- Schema 38 (`skills.archived`, `project_goal_state.active_strategy_explicit`) and
  migrations; bump `STORE_SCHEMA_VERSION` to 38.
- `goal_helpers.rs` explicit-flag load/write; `goal_state.rs` effective active strategy.
- `skill_lookup.rs` shared lookups/archived listing; `skill_helpers.rs` bundled
  materialization + archive marker; `skill_adoption.rs` archive reconciliation;
  `skills.rs` active/archived queries, slug get, archived edit rejection.
- `strategy_manifest_store.rs` status/validate/save/detach/archive/precedence;
  `strategy_store.rs` catalog with manifest + legacy + new fields.
- `plans.rs` effective strategy validation and `new_feature` fallback; update
  `part09`/`part11` expectations for route skill.
- Add store tests `part22.rs` for manifest lifecycle, invalid errors, archive/explicit
  delete, detach archive and legacy JSON compatibility.

**Verify:**
- [ ] `cargo test -p fnscope-store` (orchestrator gate)
- [ ] Store tests prove non-deletion + marker + hidden active list + explicit delete +
  route validation + legacy allowance.

**Blocked by:** Phase 1.

### Phase 3: Server routes, tools, context and watchers
**Build:**
- New `goals_parts/strategy_routes.rs` router fragment (strategy list/status/save/
  validate/detach, archived listing); merge via `goals::strategy_router()` so
  `routing.rs` stays at 450 lines.
- Extend `/api/strategies` response with manifest + archivedSkills.
- Extend `strategy.rs` tools and specs/catalog; goal context render names
  `.agents/strategy.yaml`, routes, docs, supporting skills/errors; guidance updated;
  flow watcher text references manifest/default.
- Add server route test `part29.rs` for default/invalid/valid/replace/detach/archive/
  explicit delete/protected builtin/plan rejection.

**Verify:**
- [ ] `cargo test -p fnscope-server` (orchestrator gate)
- [ ] Route test passes with exact statuses/shapes.

**Blocked by:** Phase 2.

### Phase 4: Plan UI and strategy controls
**Build:**
- `ui/src/goals/strategies.ts` pure types/normalizers/draft/route helpers (≤450 lines).
- `ui/src/goals/strategyApi.ts` HTTP helpers.
- Focused `StrategyPanel.tsx` under `ui/src/goals/`; `StrategyManifestForm.tsx` was removed
  in D-153 (Add/Edit manifest auto-creates or opens `.agents/strategy.yaml` in the file editor).
- `PlanTab.tsx`: route requirement summary, StrategyPanel, Ask assistant selects the
  `new_feature` route skill via goal-state; `GoalDialog.tsx` passes active skill id and
  `onOpenFile` callbacks; `App.tsx` wires `openFileAt` from the file workspace.
- Add UI tests in `ui/scripts/test-lib.mjs`.

**Verify:**
- [ ] `node --test ui/scripts/test-lib.mjs` (orchestrator gate)
- [ ] `bash ui/build.sh` / `node ui/scripts/check-ui.mjs` (orchestrator gate)

**Blocked by:** Phase 3 (API shapes).

### Phase 5: Docs and drift
**Build:**
- Contract §64, goal-concepts addenda, `docs/concepts/detachable-strategy.md`, feature
  pack docs, drift D-145.
- Record verification status in `VERIFY-detachable-implementation-strategy.md` (gates
  pending orchestrator).

**Verify:**
- [ ] `bash scripts/check-culture.sh` (orchestrator gate)
- [ ] `bash scripts/check-modularity.sh` (orchestrator gate; note `lib.rs` debt caps)
- [ ] `Cargo.lock` includes serde_yaml/unsafe-libyaml after cargo gate.

**Blocked by:** Phases 1–4.

## Phase Dependencies

Phase 1 → Phase 2 → Phase 3 → Phase 4 → Phase 5. UI helpers only depend on contract
shapes; server tests depend on store behavior.

## Test Strategy

- Model unit tests beside `planning_tests.rs` (strict validation, default, bundled asset
  body/bytes/dependency resolution).
- Store tests `crates/fnscope-store/src/tests/part22.rs`; existing `part09`, `part19`
  updated where plan fallback changed.
- Server tests `crates/fnscope-server/src/tests/part29.rs`; existing `part11`
  plan-skill expectation updated; plan traceability/guidance tests updated to local
  pipeline content/routes.
- UI tests appended to `ui/scripts/test-lib.mjs` for normalizers, draft round-trip,
  route selection and source wiring; existing GoalDialog tests preserved.

## Dependency Analysis (opensrc)

- **Name + version:** `serde_yaml@0.9` (workspace)
- **License:** MIT / Apache-2.0
- **Maintenance status:** maintenance (deprecated upstream in favor of serde_yaml_ng;
  widely used and stable for this strict schema).
- **Why this dep:** strict YAML deserialization with `deny_unknown_fields` and canonical
  YAML rendering without hand-rolling a parser.
- **Alternatives considered:** `serde_yaml_ng` (newer fork; not locked), manual YAML
  parser (more risk).
- **Call pattern:** `parse_strategy_manifest` uses `serde_yaml::from_str` into
  `StrategyManifest` then validates; `render_strategy_manifest` uses
  `serde_yaml::to_string`; HTTP PUT also accepts JSON manifest objects and renders
  canonical YAML. `Cargo.lock` needs `serde_yaml` + `unsafe-libyaml` entries (existing
  `indexmap`, `itoa`, `ryu` are already locked); orchestrator cargo gate updates it.

No new UI dependencies.

## Rollout

Additive schema 38 migrations; existing projects keep working with the zero-file default
manifest and builtin/legacy ids. Bundled skills resolve in memory on list/get without
disk writes; explicit `materialize_skill` writes only a selected skill and cleanup removes
only fnscope-owned builtin files; existing custom skills untouched until a manifest
replacement/detach archives displaced ones.
Rollback is safe: dropping the manifest or new tables/columns leaves existing data.

## Risk Notes

- `Cargo.lock` is not hand-edited; orchestrator must commit lockfile changes after
  `cargo test` resolves `serde_yaml`.
- `routing.rs` and `crates/fnscope-server/src/lib.rs` are at their modularity debt
  ceilings; new routes were kept in `goals_parts/strategy_routes.rs` and `goals.rs` to
  avoid growing them. `crates/fnscope-model/src/lib.rs` must stay exactly 3155 lines;
  check rustfmt doesn't wrap edited lines without compensating whitespace.
- Bundled dependent skills include local anchor files verbatim; future changes to local
  skills require refreshing the copied assets and tests detect body drift.
- `serde_yaml` 0.9 is upstream-deprecated; if a future workspace migration replaces it,
  keep the same strict behavior/tests.
- Browser/desktop/CLI surfaces and full gates remain orchestrator work.
