# PRD-TRD: Detachable Implementation Strategy

**Slug:** detachable-implementation-strategy
**Status:** Approved
**Date:** 2027-01-01
**Route:** feature-pipeline (goal-stack delegated implementation)
**Contract:** `docs/contract/rust-api.md` §64 (additive, store schema 38)

## Why This Exists

fnscope already had two built-in execution strategies and a small short instruction
text for each, plus freeform legacy JSON strategy files. That left two gaps: strategy
instructions drifted from the real local `feature-pipeline` / `surgical-change` skill
bodies, and there was no strict project-level way to declare which skills serve the
"new feature" and "bug or gap" routes, which docs they require, or which supporting
skills they rely on. Planning could also save a plan under any skill, silently bypassing
the active pipeline, and replacing a strategy risked losing user-authored skills.

This pack makes the strategy a strict pointer manifest at `.agents/strategy.yaml` (with a
zero-file built-in default), bundles the local skills and their dependencies into the
binary, routes plan creation through the active strategy's skills, and archives displaced
custom skills instead of deleting them.

## Behavioral Spec

### Scenario 1: Zero-file default works
**Given** a project with no `.agents/strategy.yaml`
**When** the user opens Plan by patch, calls `GET /api/strategies?scopeId=`, or calls
`strategy.get` / `strategy.list`
**Then** active strategy is `feature-pipeline`; the manifest status has
`source:"default"`, `present:false`, `valid:true` and the default routes
`new_feature -> feature-pipeline` with required docs GRILL, PRD-TRD, IMPL and
`bug_or_gap -> surgical-change` with `sync_docs:true`.

### Scenario 2: Valid manifest auto-activates
**Given** a project with `.agents/skills/team-plan/SKILL.md` and a valid
`.agents/strategy.yaml` with `id: team-flow`, `routes.new_feature.skill: team-plan`
**When** the manifest is saved via `PUT /api/scopes/{id}/strategy` or already exists on
disk
**Then** `activeStrategyId` becomes `team-flow` without an explicit user selection;
`/api/strategies` lists it with routes/supportingSkills/source `project`; the file is
written with LF endings; and `strategy.get("team-flow")` returns the route definitions.

### Scenario 3: Explicit selection and legacy strategies stay compatible
**Given** a valid manifest `team-flow`
**When** the user calls `PUT /api/scopes/{id}/goal-state {"activeStrategyId":"surgical-change"}`
(or selects a legacy `.agents/strategies/*.json` strategy)
**Then** `goal_state` and `/api/strategies` report the explicit strategy; replacing the
manifest keeps that explicit non-manifest choice; selecting no/empty strategy or
detaching returns to `feature-pipeline`; legacy JSON manifests remain listable/selectable
with `source:"legacy"` and their plans keep the old skill allowance.

### Scenario 4: Invalid manifests surface clear errors
**Given** a manifest with schemaVersion 2, unknown field, missing route, invalid
required_docs, duplicate supporting skills, reserved builtin id, or a missing/archived
route skill
**When** it is saved via PUT, validated via POST `/strategy/validate`, or is already on
disk when status/listing/state is read
**Then** PUT returns 400 with an actionable error and does not write the file; validate
returns a manifest status with `valid:false` and `error`; an on-disk invalid manifest
keeps `source:"project"`, `present:true`, `valid:false`, `error` set, is not selectable
and falls back to a known stored strategy or `feature-pipeline`.

### Scenario 5: Bundled skills match local content
**Given** any project
**When** built-in skills are listed or read (`list_skills`, `skill.get`, `skill.get`
tool)
**Then** the 16 local skills (feature-pipeline, surgical-change and 14 referenced
dependencies) resolve as builtins in memory; listing/reading creates no `.agents/skills`
files; explicit `materialize_skill` for one selected builtin writes its `SKILL.md`
(equal to bundled bytes) and exact companion files (for example feature-pipeline's
`PRD-TRD-FORMAT.md`/`IMPL-FORMAT.md`, tdd/grill-with-docs/agent-notify companions) and
writes no other builtin; builtin skill instructions equal the exact local body after
frontmatter; builtins remain read-only/protected.

### Scenario 6: Plans route through the active strategy
**Given** a valid manifest with `new_feature.skill: team-plan` and supporting `tdd`
**When** a plan is saved (HTTP or `plan.upsert`) with a `skillId` of `team-plan`, `tdd`, a
missing skill, or an omitted `skillId`
**Then** route/supporting skills (id or slug) are accepted and stored under the resolved
skill id; omitted `skillId` resolves to the `new_feature` route skill; disallowed or
unknown skills return an actionable error naming the active strategy, allowed skills,
routes and `supporting_skills`; archived skills are rejected.

### Scenario 7: Replacement/detach archives, never deletes
**Given** a project custom skill `team-plan` referenced by the active manifest
**When** the manifest is replaced without `team-plan`, or detached, or the active goal
skill is `team-plan`
**Then** the skill folder and `SKILL.md` remain with a `.fnscope-archived` marker and
`archived:true` in the store; active `list_skills` hides it; `get_skill`/archived listing
returns it with `archived:true`; active skill resets to `builtin-default`; manifest
validation rejects using it; replacement returns it in `archivedSkills`; explicit
`DELETE /api/scopes/{id}/skills/{id}` deletes folder and row; builtins cannot be
deleted/edited/archived.

### Scenario 8: UI controls and assistant routing
**Given** the Plan by patch workspace
**When** the user views the strategy area
**Then** the active manifest id/name/description, both routes with skill/required docs/
sync docs, supporting skill availability, validation errors and archived skills are
visible; the selector switches strategies; the compact form adds/replaces a manifest;
detach removes it; archived skills can be inspected and deleted; "Ask assistant to plan"
selects the `new_feature` route skill through goal-state before opening the assistant.

## Simulation Contract

A post-impl simulation should exercise the store/HTTP/UI behavior with:
- temp project + `Store::open`: save a valid manifest referencing a custom project
  skill, verify auto-active state, route validation error and archive marker/DB state,
  replace/detach, explicit delete, and zero-file default status.
- router requests: `GET /api/strategies`, `GET/PUT/DELETE /api/scopes/{id}/strategy`,
  `POST .../strategy/validate`, `GET .../skills/archived`, `DELETE .../skills/{id}`,
  `PUT .../goal-state` and `POST .../plans` rejection with `not allowed by active
  strategy`.
- UI pure tests: manifest/strategy normalizers, starter manifest, route skill
  resolution; source assertions for `StrategyPanel`, `PlanTab`, `GoalDialog` and `App`
  (the old `StrategyManifestForm` was removed on 2027-01-02; Add/Edit manifest opens
  `.agents/strategy.yaml` in the file editor).

## Technical Design

### Data Models
Additive model types in `crates/fnscope-model/src/planning_manifest.rs`:
`StrategyManifest`, `StrategyRoutes`, `StrategyRoute`, `StrategyManifestStatus`,
`StrategySkillBinding`, `StrategySaveOutcome`, `StrategyDetachOutcome`, plus constants
`STRATEGY_FILE_PATH`, `STRATEGY_SCHEMA_VERSION`, `DEFAULT_STRATEGY_MANIFEST_ID`,
`ROUTE_NEW_FEATURE`, `ROUTE_BUG_OR_GAP`, `STRATEGY_REQUIRED_DOCS` and functions
`default_strategy_manifest`, `parse_strategy_manifest`, `render_strategy_manifest`,
`strategy_manifest_instructions`, `default_strategy_manifest_status`. Strict serde uses
`deny_unknown_fields`; validators enforce schemaVersion 1, safe lowercase ids/slugs,
non-empty name, both routes, docs restricted to GRILL/PRD-TRD/IMPL with no duplicates,
unique supporting skills.

`ExecutionStrategy` gains `routes` (skipped when empty), `supporting_skills` and
`source` (`builtin` | `project` | `legacy`). `SkillRecord` gains `archived: bool`.
`GoalContext` gains optional `strategy` and `strategy_manifest`. Store schema 38 adds
`skills.archived` and `project_goal_state.active_strategy_explicit` with additive
migrations; `STORE_SCHEMA_VERSION` is 38.

### Bundled Skills
`crates/fnscope-model/src/planning_bundled_skills.rs` includes exact bytes with
`include_bytes!` from `crates/fnscope-model/src/skills/<slug>/`. The asset list is
anchored on `feature-pipeline` (`SKILL.md`, `PRD-TRD-FORMAT.md`, `IMPL-FORMAT.md`) and
`surgical-change/SKILL.md`, plus agent-notify (+ references), caveman, cline-one, drift,
execute-pack, feature-pipeline-review, grill-with-docs (+ FORMAT files), handoff,
opensrc, plain-english-first (+ quick reference), say, situation-awareness, speechspark
and tdd (+ five guides). `bundled_skill_record` extracts frontmatter description and
exact Markdown body as instructions. `strategy_skills()` returns these 16 records;
`builtin_skills()` returns 20 total (default + 3 tool cookbooks + 16).
`write_skill_file_with` writes exact bundled bytes + companion files (ownership marker
protects SKILL.md; missing/changed owned companions update; unmarked user files are
preserved); builtin protection extends to all bundled ids.

### Store Behavior
- `strategy_manifest_status`: absent → default status; present → read/parse/validate
  with `source:"project"`, skill resolution against builtin + active custom rows
  (archived excluded), `resolvedSkills`/`missingSkills` and error.
- `save_strategy_manifest`: reconcile skills, parse/validate strict, reject missing
  skills/reserved ids/legacy collisions, write LF YAML, archive old referenced custom
  skills dropped by the new manifest, update active strategy pointer (`explicit=false`
  auto unless another known explicit strategy), return outcome.
- `detach_strategy_manifest`: remove file if present, archive old custom refs not in
  default manifest, set active strategy `feature-pipeline` explicit=false, return outcome.
- `effective_goal_state_for`: zero manifest -> stored known/default; valid project
  manifest + !explicit -> manifest id; explicit known -> stored; invalid/unknown ->
  default. `goal_state`, `set_goal_state*`, `set_active_strategy`, `list_strategies`
  and `goal_context` use this effective state.
- `archive_skills_not_in_new`: old manifest referenced slugs minus new/default refs,
  active custom rows only; writes `.fnscope-archived` in existing skill folder(s), sets
  `archived=1`, resets active skill if needed; never writes files for builtins.
- `save_plan`: resolves effective strategy before transaction; when routes/supporting
  exist, omitted skillId = `new_feature` route skill, explicit skill must resolve to an
  active allowed route/supporting skill, error names strategy/allowed/routes/
  supporting_skills; legacy no-route strategy keeps active/default skill allowance.
- `list_skills` excludes archived and resolves builtins in memory without disk writes;
  `get_skill` resolves builtins/custom slugs without disk writes and returns archived
  flagged; `materialize_skill` writes only the selected skill; `cleanup_materialized_builtin_skills`
  removes only fnscope-owned builtin files; `update_skill` rejects archived; `delete_skill`
  deletes archived custom folders/rows; active skill pointers reject archived; reconcile
  honors/removes archive markers.

### API Contracts
Listed exactly in `docs/contract/rust-api.md` §64: `GET /api/strategies?scopeId=`,
`GET/PUT/DELETE /api/scopes/{id}/strategy`, `POST .../strategy/validate`,
`GET .../skills/archived`, existing
`GET/DELETE /api/scopes/{id}/skills*`, `PUT goal-state`, `POST plans`. PUT accepts raw
YAML (`text/yaml`), `{ "yaml": "..." }`, or a JSON manifest object; invalid manifests
return 400 `{ error }`; validate returns 200 `{ ok:true, manifest }` with `valid:false`
for invalid input. Tools `strategy.list/get/select` expose routes/supporting/source/
manifest/archived; goal context/guidance name `.agents/strategy.yaml`, routes, required
docs and supporting skills.

### Dependencies
`serde_yaml = "0.9"` added to workspace and `fnscope-model` only (strict YAML parsing).
No new UI dependencies. `Cargo.lock` must include `serde_yaml` and `unsafe-libyaml`
(existing `indexmap`, `itoa`, `ryu` are already locked); orchestrator cargo gate updates
the lockfile.

### Architecture Notes
- Model owns pure schema/validation/assets/defaults.
- Store owns file/DB/reconciliation/archive/plan validation (`strategy_manifest_store.rs`,
  `strategy_store.rs`, `skill_lookup.rs`, `skill_helpers.rs`, `skill_adoption.rs`,
  `skills.rs`, `plans.rs`, `goal_state.rs`, `goal_helpers.rs`).
- Server owns HTTP parsing/routes in `goals_parts/strategy_routes.rs` merged via
  `goals::strategy_router()` (keeps `routing.rs` ≤450 lines) and tools/context updates.
- UI has pure shapes/normalizers in `ui/src/goals/strategies.ts`, fetch helpers in
  `strategyApi.ts`, and focused `StrategyPanel.tsx`; PlanTab displays route requirements and
  routes Ask assistant through the `new_feature` skill. The in-app manifest form was removed
  in D-153: **Add manifest** auto-creates a starter manifest with the existing PUT route and
  opens `.agents/strategy.yaml` in the file editor (`openFileAt`), while **Edit manifest**
  opens the existing file directly.

## Non-Goals
- No automatic creation of missing external skills or changing local skill library.
- No hard-delete migration for legacy skills or strategies.
- No full in-browser YAML editor or server-side skill body editing for builtins.

## Out of Scope (Future)
- Optional skill restore button (removing `.fnscope-archived` manually is supported).
- CLI commands for strategy manifest editing (store/HTTP/tools first).
- Multi-manifest selection or named strategy libraries.

## References
- `docs/contract/rust-api.md` §64
- `docs/concepts/detachable-strategy.md`
- `docs/features/detachable-implementation-strategy/GRILL-detachable-implementation-strategy.txt`
- `docs/drift.md` D-145
- `.agents/skills/feature-pipeline/` and `.agents/skills/surgical-change/` (local anchor)
