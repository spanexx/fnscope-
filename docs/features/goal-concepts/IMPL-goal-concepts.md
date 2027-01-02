# IMPL — Goal, detachable Skill and per-patch Plan

Pack: `goal-concepts`
Route: feature-pipeline
Worktree: `feature/goal-concepts`

## Phase 0 — Docs and simulation
- [x] GRILL-goal-concepts.txt locked with decisions
- [x] PRD-TRD-goal-concepts.md
- [x] IMPL-goal-concepts.md
- [x] simulate-pre.sh (design simulation before code; 10 expected design gaps recorded)
- [x] Drift entry D-50 for the additive contract and locked-contract note

## Phase 1 — Model + store (schema 20)
- [x] fnscope-model: `GoalRecord`, `GoalRevision`, `SkillRecord`, `GoalState`, `PlanPatch`,
      `PlanRecord`, `GoalContext`, `DEFAULT_SKILL_ID`, `default_skill`, `parse_goal_text`.
- [x] fnscope-store: schema 20 tables (v19 concept rows/columns migrate to skills), goals/revisions update flow, proposals approve/reject, custom skills materialized into `.agents/skills/<slug>/SKILL.md` (builtins resolve in memory; explicit selected-skill materialization/cleanup added 2027-01-02), plans/patches with validation, goal-state, goal-context, forget cleanup; unit tests.

## Phase 2 — Server routes
- [x] goals routes module + router wiring, error mapping 400/404, goal-state endpoints.
- [x] `skill`/`plan` routes with validation.
- [x] Server tests for HTTP routes.

## Phase 3 — Agent tools + context
- [x] `agent/tools/goal.rs` tools registered in `build_registry`.
- [x] catalog specs + plan-mode allow list + permission plan allow rules.
- [x] `agent/goal_context.rs` rendering + injection into `answer_in_scope` shared context.
- [x] guidance update; tests for tools and context.

## Phase 4 — CLI
- [x] `goal`/`skill`/`plan` subcommands and dispatch.
- [x] CLI tests/import parse.

## Phase 5 — UI
- [x] `ui/src/lib/goals.ts` pure helpers/types + API client functions.
- [x] Shared `AppModal` shell + `MarkdownPreviewModal` used for folded goal/skill previews.
- [x] Folded Goal and Skill lists (name + description rows), Add Skill modal, goal list/editor
      swap, Plan by patch tabs.
- [x] TopBar Goal button + App wiring.
- [x] `ui/src/lib/typeLinks.ts` + clickable type badges in Inputs/Outputs + App wiring.
- [x] UI tests.

## Phase 6 — Gates, docs and surfaces
- [x] format, targeted tests, full workspace tests, UI tests, UI check, UI build.
- [x] Contract §46, drift D-50/D-51, verify report, post-impl simulation, reconcile docs.
- [x] Install browser/WSL CLI/Windows CLI/Tauri desktop; `check-surfaces.sh` (`SURFACES_OK`,
      UI stamp `d750d2996255e650`, workflow run `50332750421`).
- [x] Browser walkthrough: created `Goal Walkthrough`, wrote/imported Markdown goal, swapped
      skill, prompted in-browser AI to produce schemas/drafts/3-patch plan, verified clickable
      type and plan links; updated goal ledger.

## Addendum — 2027-01-01 detachable strategy manifest delivery note

The strategy/skill contract changed additively under
`docs/features/detachable-implementation-strategy/`: `.agents/strategy.yaml` pointer
manifests, bundled local skills with companion files, archived custom skill lifecycle,
route-aware plan skill validation, Plan UI strategy panel/form, and schema 38
(`skills.archived`, `project_goal_state.active_strategy_explicit`). Existing goal/skill/plan
routes and builtin strategy ids remain; plan `skillId` now defaults to the active
`new_feature` route skill when strategy rules exist. Verification is pending the
orchestrator gates; see `VERIFY-detachable-implementation-strategy.md` and drift D-145.
