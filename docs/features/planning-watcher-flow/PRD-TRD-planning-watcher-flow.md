# PRD-TRD — Planning Watcher and inbuilt implementation flow

Pack: `planning-watcher-flow`
Route: feature-pipeline
GRILL: `docs/features/planning-watcher-flow/GRILL-planning-watcher-flow.txt`
Contract: `docs/contract/rust-api.md` §63 (additive)

## 1. Why this exists

The planning system stores goals, skills and ordered plan patches, but patches do not
quote the goal they serve, plans do not notice goal revisions, agent task checklists are
disconnected from plans, and annotations/Change Blueprints have no link back to a plan.
The watcher stack already runs deterministic checks and a read-only bounded LLM wake; it
has no built-in planning supervisor and no watcher that checks whether implementation
work follows the requested flow.

This pack adds the four pieces the user specified: a built-in Planning Watcher
(`nudge` default), goal-quoted plan links with deterministic coverage/progress, two
inbuilt implementation strategies (`feature-pipeline`, `surgical-change`) as detachable
plugins, and a built-in implementation-flow compliance watcher. Enforcement stays
advisory: watchers produce findings and staged prompts only.

## 2. What it does (behavioral spec)

### Goal areas and quoted plan patches
- The approved goal is split deterministically into areas (list/numbered items if any,
  else headings if any, else paragraphs; every constraint is an area; fallback title).
  Each area has a stable content-hash id, a title and its exact quote.
- `goal.get` and HTTP goal detail return `areas`.
- `plan.upsert` accepts optional `goalRefs: [{quote, areaId?}]` per patch (a plain string
  is accepted as `quote`). Each quote must appear in the active goal revision's intent or
  constraints after whitespace normalization; an `areaId` must match a real area that
  contains the quote. Invalid refs are rejected with a clear error.
- A `dependsOn` id that is not defined in the same `patches` payload fails with an
  actionable message naming the supplied ids.
- The plan progress helper returns patch done/total, goal coverage covered/total and
  percentages; info-only.

### Built-in watchers
- Two profiles are seeded idempotently and marked builtin: `builtin-planning`
  (fnscope planning supervisor) and `builtin-flow` (fnscope implementation-flow
  supervisor). Both default to `nudge`, persistent, read-only and cannot be deleted;
  users can update mode/thresholds/instructions.
- Every watcher still runs the existing five deterministic blueprint checks.
- `builtin-planning` adds deterministic goal/plan findings:
  - no approved goal (warn), no plan for the goal (warn),
  - plan revision behind goal (warn),
  - goal areas not covered by any patch quote (warn per area),
  - patches with no valid goal quote (warn); stale plan also covers invalid quote,
  - info progress finding with percentages, info coverage finding.
  Its LLM wake may add industry-standard and novel-feature suggestions strictly as
  `info` findings; info-only findings never escalate (existing loop breaker).
- `builtin-flow` adds deterministic implementation-flow compliance findings:
  - active strategy unknown (warn),
  - Change Blueprint with feature-pipeline strategy missing planId/patchId (warn),
  - Change Blueprint with surgical-change strategy missing annotation/patch/plan link
    (warn),
  - Change Blueprint referencing unknown plan or patch (error/halt),
  - latest task item referencing unknown plan/patch (error/halt),
  - task in progress/completed without a patch link when feature-pipeline is active
    (warn),
  - plan patch in_progress with no linked non-rejected Change Blueprint and no open task
    (warn),
  - agent-authored active annotation note without plan/patch link (warn),
  - info finding when an applied change's patch status is still not done.

### Execution strategies (inbuilt and detachable)
- Code-owned builtins: `feature-pipeline` and `surgical-change`. Each has an id, name,
  description, kind (`pipeline`/`surgical`), instructions, ordered workflow steps and
  default watcher mode `nudge`; both are also builtin skills resolved in memory
  (read-only, visible via `skill.list`/`skill.get`, never materialized by list/read).
- Custom strategy manifests load from `<project>/.agents/strategies/*.json`
  (`id`, `name`, `description`, `instructions`, optional `kind`, `watcherMode`,
  `workflow`); malformed or conflicting ids are ignored.
- `project_goal_state.active_strategy_id` defaults to `feature-pipeline`. It is returned
  in goal state, injected in the compact goal workspace prompt pointer, and selectable
  through `strategy.select` (mutating tool) or `PUT /api/scopes/{id}/goal-state`.
- Tools: `strategy.list`, `strategy.get`, `strategy.select`; HTTP: `GET /api/strategies`
  (builtins + custom manifests for a scope with `?scopeId=`).

### Links to work
- Task items (`todo_write` / OpenCode todos) carry optional `planId`, `patchId`,
  `goalRef`; they are echoed in the active-task prompt line and persisted in the
  `TasksUpdated` event payload.
- Annotations carry optional `planId`, `patchId` stored on the annotation itself;
  creation and `annotation.note` accept optional planId/patchId, and the store exposes
  `link_annotation_plan` for updates.
- Change Blueprints carry optional `planId`, `patchId` and `strategyId`; preview creation
  accepts them. Applying a verified blueprint still resolves linked annotations exactly
  as today.
- `plan.upsert` still replaces the plan's patches and validates schema/draft refs. In
  addition, when the project has at least one stored schema or draft, a patch with
  `status: "done"` must carry non-empty stored `schemaIds` and/or `draftIds`; empty links are
  rejected with an actionable error naming both missing fields and
  `blueprint.listSchemas` / `blueprint.listDrafts` (code-first work rescan via
  `workspace.scanProject` and backfill real scanned ids before closing). `planned` and
  `in_progress` patches may omit links, and a project with zero schemas/drafts is exempt so
  pure docs/config patches can close.
- `builtin-flow` adds a deterministic `patches-no-blueprint-links` warning backstop when a
  stored plan has done patches with empty `schemaIds` and `draftIds` while the Blueprint has
  records; guidance and catalog descriptions teach attaching/backfilling links before
  marking a patch done.

## 3. Simulation contract

`simulate.sh` (post-impl) must demonstrate:
1. Goal areas deterministic from a markdown goal with bullets + constraint.
2. plan.upsert validating quote and rejecting unknown dependency with actionable message.
3. Progress/coverage percentages info.
4. `builtin-planning` seeded nudge, deterministic stale/uncovered findings, info-only
   complete behavior.
5. `builtin-flow` seeded nudge, unlinked change/task/patch/annotation findings, unknown
   reference halts, and `patches-no-blueprint-links` backstop for legacy done patches.
6. Builtin strategies listed, selectable and readable as in-memory skills; custom strategy JSON
   loads.
7. Task/annotation/change link fields round-trip through store/API.
8. Done patches with empty links fail when schemas/drafts exist; planned/in_progress and
   empty-store done patches succeed; valid links clear the flow warning.

## 4. Technical design

### Schema 34 (additive)
- `plan_patches.goal_refs_json TEXT NOT NULL DEFAULT '[]'`
- `annotations.plan_id TEXT`, `annotations.patch_id TEXT`
- `change_blueprints.plan_id TEXT`, `change_blueprints.patch_id TEXT`,
  `change_blueprints.strategy_id TEXT NOT NULL DEFAULT ''`
- `project_goal_state.active_strategy_id TEXT NOT NULL DEFAULT 'feature-pipeline'`
Migration checks `PRAGMA table_info` before each `ALTER TABLE`; existing rows read as
empty/default. `forget` unaffected (tables already cascade/deleted).

### Model (`fnscope-model`)
- `GoalArea`, `GoalRef` (custom deserialize accepts string or object), `goal_areas`,
  `normalize_goal_quote`, `goal_quote_in_goal`, `plan_progress`.
- Add `goal_refs: Vec<GoalRef>` to `PlanPatch`.
- Add `plan_id`, `patch_id` to `Annotation`.
- Add `plan_id`, `patch_id`, `strategy_id` to `ChangeBlueprint`.
- Add `active_strategy_id` to `GoalState` with default `feature-pipeline`.
- `ExecutionStrategy` + `builtin_strategies`, `builtin_strategy`,
  `is_builtin_strategy_id`; builtin strategy skills appended to `builtin_skills()`.

### Store (`fnscope-store`)
- Plans: save/load `goal_refs_json`; validate quotes against loaded goal revision; better
  dependency error listing payload patch ids; require stored schema/draft links on done
  patches when the project has blueprint records (empty-store exempt); expose
  `goal_areas` via callers.
- Annotations: load/insert/update optional plan/patch links; helper `link_annotation_plan`.
- Change Blueprints: persist/load plan/patch/strategy; preview creation accepts them.
- Goal state: load/write `active_strategy_id`; `set_goal_state_with_strategy` validates
  all pointers atomically in one transaction; helper `set_active_strategy`; strategy catalog loader reads
  project `.agents/strategies/*.json` + builtins.
- Watchers: seed two builtin profiles idempotently; `is_builtin_watcher_id`; deny delete
  of builtin; `latest_project_tasks(root)` returns newest TasksUpdated payload for the
  project's session.

### Server
- `agent/tools/goal.rs`: goal.get includes `areas`; plan.upsert schema adds `goalRefs`;
  `strategy.list/get/select`; annotation.note accepts planId/patchId; annotation list/get
  return fields automatically.
- `agent/catalog.rs`, `permission.rs`, `opencode.rs`, `code_manifest*`, `guidance.rs`:
  register/advertise/mutability for new tools; strategy pointer in guidance/context.
- `source_control/blueprints.rs`: preview input accepts `planId`, `patchId`,
  `strategyId`; store persists; apply/resolve unchanged.
- `watchers/checks.rs` + new `watchers/planning_checks.rs`: deterministic planning/flow
  findings appended by profile id. `watchers/instructions.rs`: planning standards/novel
  info-only instruction and flow compliance instruction.
- `goals_parts` routes: goal detail includes `areas`; goal-state reads/writes strategy;
  `GET /api/strategies` route in routing.rs.
- Watcher views include `builtin` boolean.

### UI
- `ui/src/goals/goals.ts` normalizes patch `goalRefs`, `GoalArea`, strategy fields and
  active strategy; `GoalDialog.tsx` shows active strategy selector, per-plan
  progress/coverage and quoted goal refs.
- Annotations creation/display tolerates plan/patch links; Change Blueprint payload
  unchanged unless key fields present.
- Watcher UI shows builtin badge and keeps mode editable; default profiles appear in the
  watcher settings list.

### Non-goals
- No hard permission gate blocking edits that skip the workflow (advisory only).
- No backend runner that executes plan patches or auto-marks patch done.
- No rewrite of the existing annotation/Change Blueprint authority rules.

## 5. Verification

- Store tests for schema 34 migration, goal area validation/rejection, strategy
  catalog/custom manifest, annotation/change links, builtin watcher seeding/delete guard,
  latest project tasks.
- Server tests for goal areas, plan.upsert goalRefs + dependency error, strategy tools,
  planning/flow deterministic findings and info-only escalation, watcher profile views,
  Change Blueprint preview links.
- Agent tests for TaskItem linked fields parse/round-trip.
- UI tests for normalizers/progress/strategy display.
- Full gates + surfaces + browser lane screenshot.
