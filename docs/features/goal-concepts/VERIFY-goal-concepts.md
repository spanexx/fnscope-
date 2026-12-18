# VERIFY — Goal, detachable Skill and per-patch Plan

Pack: `goal-concepts`
Date: 2026-12-18
Worktree branch: `feature/goal-concepts`

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (all workspace suites; store 65, server 323, UI 177) |
| `npm --prefix ui test` | pass (177 tests; +3 new tests for goal parsing/normalization and type links) |
| `npm --prefix ui run check` | `UI_CHECK_OK (160 source files)` |
| `bash ui/build.sh` | rebuilt `ui/dist` (stamp embedded in `index.html`) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash docs/features/goal-concepts/simulate-post.sh` | `POST_SIM_OK` |
| `bash scripts/check-surfaces.sh` | pending surface install |

## Scenario evidence

1. **Store schema 19 + migration + forget.** `docs/features/goal-concepts/simulate-post.sh` runs
   `cargo test -p fnscope-store goal` and `skills_include_builtin`: `schema_nineteen_migrates_goal_tables_from_a_v18_store`,
   `goal_revisions_stay_user_owned_and_require_approval`, `skills_include_builtin_and_support_custom_swap_and_delete`,
   `plans_validate_patch_references_and_feed_goal_context`, `forget_removes_goal_skill_and_plan_rows`.
2. **HTTP routes.** `cargo test -p fnscope-server goal_skill_plan_routes`: round-trips goals,
   user edits, proposal approve/reject, skills (builtin protected), goal-state, plans with
   schema validation, 400/404 mapping.
3. **Agent tools + prompts.** `agent::tools::goal` tests prove `goal.proposeEdit` never changes the
   live goal before approval, builtin skill is listed, and `plan.upsert` validates references.
   `agent::goal_context` test proves the rendered prompt block includes skill instructions,
   approved goal, constraints, latest plan patches (schema/draft/dependency links) and pending
   proposals. `wave1_golden_tool_manifest_and_typed_specs` proves the tools are registered and
   plan mode advertises only read tools; `fnscope-agent` plan policy test proves read tools are
   allowed and mutations denied.
4. **CLI.** `cargo test -p fnscope goal_skill_and_plan_subcommands` proves `goal import/approve`,
   `skill import`, and `plan list` parse.
5. **UI.** `npm --prefix ui test` covers `parseGoalText`, `parseSkillText`, goal/revision/skill/
   plan normalization, `planProgress`, `latestPlan`, and `resolveTypeLink` (exact ids, names,
   arrays, wrappers, unions, inline-object non-match, schema-over-draft tie-break).

## Surface delivery

(pending) Rebuild/reinstall WSL CLI, Windows CLI, Tauri desktop and browser server; record
`check-surfaces.sh` output and live walkthrough evidence here.

## Browser walkthrough

(pending) Create a project in browser, import a goal, open the in-browser assistant, ask it to
plan from the goal, and confirm per-patch plan, active skill instructions and clickable types.
