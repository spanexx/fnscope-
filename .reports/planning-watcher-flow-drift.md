# Drift report — planning-watcher-flow

Scope: review of GRILL / PRD-TRD / IMPL / contract §63 against the implementation in the feature worktree.
Result: **no P0 gaps found**. Concrete gaps below are prioritized P1/P2.

## P1

1. **`builtin-planning` LLM findings are not forced to `info`**
   - Contract §63 (lines 4190-4191): the Planning Watcher LLM wake may add industry-standard and novel-feature suggestions **as info findings only**; info-only findings never escalate. GRILL/PRD repeat this.
   - Actual: `watchers/verdict.rs` `parse_findings` (195-249) accepts `error`/`warn` from any model reply, and `parse_verdict`/`combine_verdict` (253-292, 310-380) do not clamp or reject non-info findings for `builtin-planning`. A model returning `warn`/`error` (or `verdict: "nudge"` with a `warn` finding) escalates even for the planning watcher. Only the seeded instructions ask for info.
   - Fix: force model findings for `PLANNING_WATCHER_ID` to `info` (or drop non-info), and add a regression test.

2. **Flow watcher tests plan/patch existence against only the active/latest plan**
   - Contract §63 (4196-4201) and PRD §2 say "unknown plan/patch" is an error/halt; `create_change_blueprint` validates links against **stored** plans. The store supports multiple plans per project/goal.
   - Actual: `watchers/flow_checks.rs`:
     - changes (77-103) treat any linked plan != active plan as `flow-change-unknown-plan` (error), and any patch not in the active plan as `flow-change-unknown-patch` (error);
     - tasks (232-254) and active annotations (326-352) do the same.
     - Related active-only checks: `flow-patch-progress-stale` (174-194) and `patch_work_findings` (283-307) only inspect the active plan.
   - Effect: a valid Change Blueprint/task/annotation linked to an older or non-active existing plan causes a false `halt`.
   - Fix: check existence against loaded stored plans (e.g. `list_plans`/`get_plan`) for unknown-reference errors; add a test with a second stored (non-active) plan.

## P2

3. **`set_goal_state` store API does not accept/validate `activeStrategyId`**
   - PRD technical design (store section) says `set_goal_state` validates strategy exists; contract §63 (4213-4214) says invalid values rejected by `set_goal_state`/`set_active_strategy`.
   - Actual: `store/goal_state.rs:36-86` `set_goal_state(root, active_goal_id, active_skill_id)` has no strategy parameter and no strategy validation. `goals_parts/helpers.rs:121-128` calls `set_goal_state` then `set_active_strategy` in two steps, so an invalid `activeStrategyId` returns 400 only after goal/skill changes and the goal-file sync have already committed (non-atomic partial update).
   - Fix: add strategy parameter/validation to `set_goal_state` (or wrap the route update atomically) and align docs.

4. **Promised `link_annotation_plan` helper is missing**
   - PRD technical design (store: "helper `link_annotation_plan`") / IMPL Phase 2 refer to it.
   - Actual: `store/source_control/annotation_plan_links.rs` contains only `link_annotation_change`; no `link_annotation_plan` exists anywhere.
   - Fix: implement the helper or correct the PRD/IMPL wording.

5. **`annotation.reply` link params promised by IMPL are absent**
   - IMPL Phase 3 says "annotation note/reply link params"; PRD §2 parenthetically mentions `annotation.reply`.
   - Actual: `agent/tools/goal_spec.rs:140-149`, `agent/tools/goal.rs:690-705` and `AnnotationReply` support only `changeId`; only `annotation.note` accepts `planId`/`patchId`. Contract §63 only requires `annotation.note`, so this is a PRD/IMPL-vs-code mismatch.
   - Fix: narrow IMPL/PRD wording, or add reply links if truly intended.

6. **PlanTab misses patch-progress percentage**
   - Contract §63 (4232-4234): `PlanTab` shows "plan progress and goal coverage percentages".
   - Actual: `ui/src/goals/PlanTab.tsx:184-194` shows `done/total patches done` and coverage `covered/total (%)`, but no patch-completion percentage (only `planProgress` returns done/total, no percent helper).
   - Fix: render patch percent (and add/adjust UI test).

7. **Builtin watcher UI lacks a builtin badge; delete rejection returns 500**
   - PRD UI: "Watcher UI shows builtin badge and keeps mode editable".
   - Actual: `ui/src/watchers/WatcherProfileEditor.tsx:352` hides the delete button when `profile.builtin`, but no builtin badge/indicator is rendered anywhere in the watcher UI.
   - Also `routes/watcher_profiles_routes.rs:193-197` maps the store's builtin-delete rejection to HTTP 500 instead of a client error (e.g. 400/403).

8. **Watcher tool catalog drift between server/UI/seeded profiles**
   - `watchers/types.rs:34-53` `DEFAULT_WATCHER_TOOLS` has 18 tools and omits `strategy.list`/`strategy.get` (and intentionally excludes `change.list` per test at `watchers/tests.rs:387`), while `store/watcher_builtins.rs` seeds `builtin-planning`/`builtin-flow` with 20 tools including `strategy.list`/`strategy.get`, and `ui/src/watchers/tools.ts` lists strategy tools plus omits `change.preview` from `MUTATING_WATCHER_TOOLS`.
   - Effect: malformed/empty `allowed_tools_json` falls back to the 18-tool set without strategy reads; the watcher settings grid does not show `change.preview` as locked mutating tool. Align the three catalogs (or explicitly document exclusions) and update the hard-coded 18-tool test.

9. **`flow-plan-missing` condition is narrower than contract wording**
   - Contract §63 (4193): `flow-plan-missing` (warn for pipeline).
   - Actual: `watchers/flow_checks.rs:38` emits it only when `strategy.kind == "pipeline" && context.goal.is_some() && plan.is_none()`. With pipeline active and no approved goal, no `flow-plan-missing` is emitted. Clarify whether "for pipeline" requires an approved goal; if not, drop the `context.goal.is_some()` guard.

10. **Missing tests called out by PRD verification / IMPL**
    - Store (PRD §5, IMPL Phase 2, `store/tests/part19.rs` lacks them):
      - schema-34 additive migration from an existing pre-34 DB (old rows load with defaults; `part16` only asserts `STORE_SCHEMA_VERSION == 34`);
      - `forget` still deletes child rows with the new links;
      - malformed/colliding custom strategy manifests ignored;
      - `latest_project_tasks` newest selection across sessions;
      - strategy skills materialized at `.agents/skills/feature-pipeline/SKILL.md` and `.agents/skills/surgical-change/SKILL.md`.
    - Server (PRD §5):
      - builtin watcher profiles in `GET /api/watchers` / scoped views with `builtin: true`, and delete guard through HTTP;
      - Change Blueprint HTTP preview and `change.preview` tool accepting `planId`/`patchId`/`strategyId` (store test covers persistence only), plus hunk validation/no-write behavior;
      - `builtin-planning` LLM reply clamp to info (gap 1).
    - Agent (PRD §5, IMPL Phase 1): no test for `TaskItem` `planId`/`patchId`/`goalRef` parse, `TasksUpdated` payload round-trip, or active-task line in `fnscope-agent`; existing `todo_write` controller test uses unlinked tasks only.
    - UI (PRD §5): no test for `normalizeStrategy`/`fetchStrategies`/strategy display or watcher builtin badge; `ui/scripts/test-lib.mjs` covers `goals.ts` normalizers/progress/coverage but not `strategies.ts`.

## Checked and aligned (no gap)

- Schema 34 DDL/migration columns and defaults (`store/migrations.rs:308-386`, `schema.sql:405,412,442-468`); `STORE_SCHEMA_VERSION = 34`.
- `goal_areas` extraction rules/content-hash ids, `GoalRef` string/object deserialization, quote/area validation, `plan_progress` shape; goal.get and HTTP goal detail return `areas`.
- `plan.upsert` `goalRefs` schema/validation and actionable `dependsOn` error naming supplied ids.
- Builtin watcher seeding (`builtin-planning`, `builtin-flow`, mode `nudge`, persistent, read-only), store delete guard, profile view `builtin` bool; deterministic planning/flow check keys exist.
- Builtin strategies `feature-pipeline`/`surgical-change`, custom manifest loader, active strategy persistence/validation, `GET /api/strategies`, `PUT goal-state` handling, `strategy.list/get/select` tools, plan-mode/mutating classification.
- Task link fields, annotation links, Change Blueprint links, preview helper validation, OpenCode todo observation link preservation, goal-context active strategy pointer, PlanTab strategy selector/stale state/quoted refs.

## Resolution

- P1.1 fixed: watchers/verdict.rs clamps builtin-planning model findings to info; regression test planning_watcher_llm_findings_are_clamped_to_info.
- P1.2 fixed: watchers/flow_checks.rs validates plan/patch links against all stored plans (BTreeMap plan->patches); regression test flow_watcher_accepts_links_to_any_stored_plan.
- P2.1 fixed: store set_goal_state_with_strategy validates strategy and updates goal/skill/strategy atomically; goal-state route uses it.
- P2.2 fixed: store link_annotation_plan added.
- P2.3 fixed: PRD/IMPL wording narrowed to annotation.note links (Contract 63 unaffected).
- P2.4 fixed: PlanTab shows patch completion percentage.
- P2.5 fixed: watcher editor shows built-in badge; delete of builtin returns 400.
- P2.6 fixed: DEFAULT_WATCHER_TOOLS 20 with strategy.list/get; UI mutating list includes change.preview.
- P2.7 fixed: flow-plan-missing no longer requires an approved goal.
- P2.8 partially added: agent task link test, watcher regression tests, HTTP goalRefs/strategy route checks; remaining exhaustive migration/forget manifest edge tests accepted as non-blocking verification debt.
