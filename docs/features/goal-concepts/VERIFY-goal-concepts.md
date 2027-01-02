# VERIFY — Goal, detachable Skill and per-patch Plan

> 2027-01-01 addendum: strategy/skill contract extended by
> `docs/features/detachable-implementation-strategy/` (contract §64, schema 38):
> `.agents/strategy.yaml` strict pointer manifest, bundled local skills +
> companions, route-aware `save_plan` skill validation (`new_feature` fallback),
> archived custom skill lifecycle and Plan UI strategy controls. Verification for
> that addendum is tracked in `VERIFY-detachable-implementation-strategy.md`; this
> pack's historical evidence remains valid for the original goal/skill/plan scope.

Pack: `goal-concepts`
Date: 2026-12-18
Worktree branch: `feature/goal-concepts`
Feature commits: `3a51cf0` (goals/skills/plans + clickable types), `86f5119` (skills in
`.agents/skills`, project-scoped Goal UI, Markdown editor)

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (store 67 passed; server and all other workspace suites green) |
| `npm --prefix ui test` | pass (177 tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (161 source files)` |
| `bash ui/build.sh` | rebuilt `ui/dist` (stamp `d750d2996255e650`) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash docs/features/goal-concepts/simulate-post.sh` | `POST_SIM_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK` (browser, WSL CLI, Windows CLI, Tauri desktop all at UI sources `d750d2996255e650`) |

## Scenario evidence

1. **Store schema 20 + migrations + forget.** `simulate-post.sh` runs store goal, skill and
   `schema_twenty_*` tests: `schema_twenty_migrates_goal_tables_from_a_v18_store`,
   `schema_twenty_migrates_concept_rows_columns_and_plan_skill_ids`,
   `goal_revisions_stay_user_owned_and_require_approval`,
   `skills_include_builtin_and_support_custom_swap_and_delete`,
   `plans_validate_patch_references_and_feed_goal_context`,
   `forget_removes_goal_skill_and_plan_rows`.
2. **Goal file for agents.** `active_goal_is_materialized_at_agent_goal_file_and_cleared_without_one`
   proves `create_goal` writes `.agents/goals/GOAL.md` (heading title, Markdown intent with a
   duplicate leading title heading stripped, `## Constraints` bullets), `update_goal` and
   `approve_goal_edit` rewrite it, agent proposals leave it unchanged, multiple goals keep the
   active one on disk, switching active goal rewrites it, clearing active removes it, and
   deleting the active goal falls back to the next goal or deletes the file.
3. **Custom skills materialized; builtins read-only in memory.**
   `skills_are_materialized_under_agent_skills_folder_and_cleaned_up` proves project creation and
   listing write no builtin files, custom skill import writes the custom folder, update rewrites
   it, and delete removes the managed folder. `list_and_get_skills_leave_filesystem_untouched_for_builtins`
   proves list/get/effective read builtins in memory without creating `.agents`;
   `explicit_materialization_writes_only_the_selected_builtin_skill` and
   `cleanup_preserves_user_edited_builtin_files_and_folders` cover explicit selected-skill writes
   and owned-only cleanup. `/api/scopes/{id}/skills` returns `activeSkillId: builtin-default`
   and the existing plan kept its `skillId`.
4. **HTTP routes.** `goal_skill_plan_routes_round_trip_and_map_errors` round-trips goals, user
   edits, proposal approve/reject, skills (builtin protected), goal-state, plans with schema
   validation and 400/404 mapping.
5. **Agent tools + compact prompts.** `agent::tools::goal` tests prove `goal.proposeEdit` never
   changes the live goal before approval, builtin skill is listed, and `plan.upsert` validates
   references. `agent::goal_context` tests prove the prompt block is a compact pointer: it names
   `.agents/goals/GOAL.md`, approved goal title/revision, active skill id and
   `.agents/skills/<slug>/SKILL.md`, latest plan id and patch count, pending proposal count and
   rules, and does **not** repeat full goal intent/constraints, skill instructions or patch
   lists. `wave1_golden_tool_manifest_and_typed_specs` proves `goal.*`, `skill.*`, `plan.*` are
   registered and plan mode advertises only read tools; `fnscope-agent` plan policy test proves
   reads allowed and mutations denied. Guidance names `.agents/goals/GOAL.md` and
   `.agents/skills/<name>/SKILL.md`.
6. **CLI.** `goal_skill_and_plan_subcommands_parse_imports_and_revisions` proves `goal import`/
   `approve`, `skill import` and `plan list` parse.
7. **UI.** `npm --prefix ui test` covers `parseGoalText`, `parseSkillText`, goal/revision/skill/
   plan normalization, `planProgress`, `latestPlan`, `plainSummary`, and `resolveTypeLink`
   (exact ids, names, wrappers, unions, inline-object non-match, schema-over-draft tie-break).
8. **Project scoping of Goal UI.** With no projects, the header has no Goal button and the
   welcome screen offers only New project; removing the last project closes the dialog. A created
   project shows the Goal button; the Goal workspace header names the project and states that
   goals/skills/plans live inside it while the assistant and operator stay global.
9. **Folded lists + shared Markdown preview modal + Add Skill modal.** Goal and Skill tabs are
   folded rows showing only name and description; clicking a row opens the shared
   `MarkdownPreviewModal` (`AppModal` shell) with rendered Markdown, constraints/history/actions
   for goals or instructions/use/delete for skills. `Add Skill` opens an `AppModal` creation form
   and closes on success; goal New/Edit swaps the Goal tab to the editor rather than showing a
   form under the list. Verified in the browser: Goal list row `Book rooms for guests` opened the
   Markdown preview modal with constraints and Edit/Delete/Close; Skill list row opened the
   shared preview with its numbered workflow; Add Skill modal created `Domain first planning`,
   wrote `.agents/skills/skill-<hex>/SKILL.md` and closed; deleting it via its preview removed
   the file and restored the builtin skill as active. Plan by patch remains the ordered 1, 2, 3
   patches with schema/draft links.
10. **No-project and project browser walkthrough.** Verified in the browser tab on the rebuilt WSL
   server: empty store shows no Goal button; created project `Goal Walkthrough`; opened Goal
   workspace; wrote title + Markdown goal with Write/Preview, saved revision 1, saw Markdown
   viewer and constraints; imported a custom skill (then deleted it, back to builtin active);
   asked the OpenCode assistant to follow goal + active skill — it created Room and Reservation
   schemas, createReservation and checkAvailability drafts, and saved `Reservations plan` with
   three ordered patches linking real schemaIds/draftIds; Plan by patch showed all patches and
   clicking a schema link opened the Room inspector; in Draft Story `Room` input and
   `Reservation` return labels were buttons and clicking `Room` opened the Room schema
   inspector.
11. **GOAL.md inspector approvals and Source Control (2027-01-01).** `store::tests::part09::
    goal_proposals_and_approvals_show_in_source_control` proves pending proposals are listed as
    `goalproposal:` Source Control artifacts with diffs, approval records a modified goal
    artifact and rejection clears the pending row; server test
    `source_control_lists_pending_goal_proposal_until_approved` proves the HTTP
    `pendingApproval` flow; filesystem runtime test `write_and_patch_refuse_the_approval_owned_goal_file`
    proves assistant tools cannot write the goal file directly. UI tests cover `goalReview`
    helpers and `GoalInspector` source wiring (Approve/Reject, dirty guard, GOAL.md detection).
12. **Surface delivery.** Workflow run `50332750421` succeeded; artifacts installed to WSL CLI
    (`~/.local/bin/fnscope`), Windows CLI (`%USERPROFILE%\.local\bin\fnscope.exe`) and Tauri
    desktop NSIS (`%LOCALAPPDATA%\fnscope\fnscope-desktop.exe`). Desktop health endpoint reports
    `version: 0.19.0`, `ui_hash: d750d2996255e650`, `configured: true`,
    `opencodeAvailable: true`; `check-surfaces.sh` reports `SURFACES_OK`.
