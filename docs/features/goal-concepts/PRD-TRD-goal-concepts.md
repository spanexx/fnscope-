# PRD-TRD — Goal, detachable Skill and per-patch Plan

Date: 2026-12-18
Pack: `goal-concepts`
Route: feature-pipeline (pre-impl simulation in `simulate-pre.sh`, post-impl in `simulate-post.sh`)

## 1. Problem

fnscope starts from an empty blueprint. Nothing records why the project exists, which planning
method the user wants followed, or how the agent intends to get from the goal to schemas, draft
functions and gradual code. The user owns the goal; the agent may only propose edits. The
planning guide must be detachable so the user can replace the shipped skill with their own.
Input/return type labels in the function story must open the referenced model schema.

## 2. Data model (store schema 20, additive)

- `goals(project_id, id, title, intent, constraints_json, revision, created_at, updated_at)`
- `goal_revisions(project_id, id, goal_id, revision, title, intent, constraints_json, status,
  author, note, created_at)`; status `approved | proposed | rejected`; author `user | agent`.
- `skills(project_id, id, name, description, instructions, created_at, updated_at)`; the
  built-in default is code-owned (`builtin-default`) and merged into every listing.
- `plans(project_id, id, goal_id, goal_revision, skill_id, title, summary, created_at,
  updated_at)`
- `plan_patches(project_id, plan_id, id, position, title, summary, status, schema_ids_json,
  draft_ids_json, depends_on_json)`
- `project_goal_state(project_id, active_goal_id, active_skill_id, updated_at)`

Model types (`fnscope-model`): `GoalRecord`, `GoalRevision`, `SkillRecord`, `GoalState`,
`PlanPatch`, `PlanRecord`, `GoalContext`; constant `DEFAULT_SKILL_ID = "builtin-default"` and
`default_skill()`; `parse_goal_text()` accepts JSON (`title`, `intent`, optional
`constraints`) or plain text (first non-empty line is title, rest is intent).

## 3. Store behaviour

- `create_goal`: validates non-empty title/intent, inserts approved revision 1, activates the
  goal when the project has no active goal.
- `update_goal`: user edit; appends approved revision `max+1`, updates current goal row.
- `propose_goal_edit`: agent only; appends `proposed` revision, never changes `goals`.
- `approve_goal_edit`: flips `proposed` to `approved`, updates current goal fields/revision.
- `reject_goal_edit`: flips `proposed` to `rejected`, leaves goal unchanged.
- `delete_goal`: removes goal, revisions, its plans/patches and clears active state when needed.
- `list_skills`: built-in first, then custom by creation order, keeping built-ins in memory
  without writing `.agents/skills`; custom skills are materialized as
  `.agents/skills/<slug>/SKILL.md` (frontmatter `name`/`description` + instructions) so coding
  agents discover project skills automatically. `create_skill`, `update_skill`, `delete_skill`
  (built-in is immutable) write or remove the managed custom skill folder; `create_project`
  writes no agent files; explicit `materialize_skill` writes only the selected skill. Deleting
  the active skill resets active skill to built-in.
  Hand-authored `.agents/skills/<slug>/SKILL.md` files are adopted into custom skills on
  `create_project`, `list_skills` and `create_skill`; builtin/`fnscope-` folder slugs are skipped
  and existing files are preserved. fnscope-written skill/goal files carry a hidden
  `.fnscope-owner` digest marker; sync/delete only overwrites or removes a file whose digest
  still matches, while explicit skill/goal mutations may take over an adopted file. Explicitly
  deleting an adopted goal or skill preserves the user file and writes a `.fnscope-ignored`
  content digest so listing does not re-adopt it; editing the file changes the digest and
  allows adoption again.
- `save_plan`: creates or updates by id; resolves omitted goal from active goal and omitted
  skill from active skill; validates goal/skill existence; validates every patch's
  `schemaIds` and `draftIds` against stored schemas/drafts; validates patch titles, statuses and
  `dependsOn` patch ids; stores ordered patches.
- `goal_context`: active state, active goal, active skill, latest plan for the goal, pending
  proposals, all goals and all skills.
- Active goal file sync: `create_goal`, `update_goal`, `approve_goal_edit`, `delete_goal`,
  `set_goal_state` and `list_goals` sync the active approved goal to `.agents/goals/GOAL.md`
  (title, Markdown intent with a leading title heading stripped, constraints); no active goal
  removes a stale file only when fnscope owns it. On `create_project`, `list_goals` and
  `create_goal`, an existing non-empty `.agents/goals/GOAL.md` is adopted as the active goal
  (heading title, prose intent, `## Constraints` bullets) without rewriting the user's bytes.
  `propose_goal_edit` and rejection leave the file unchanged.
- `forget` deletes new child tables with the project.

## 4. Server API (`fnscope-server`)

All routes resolve the scope through the same store-backed project root as schemas:

- `GET /api/scopes/{id}/goals` → `{ goals, state }`
- `POST /api/scopes/{id}/goals` body `{ title, intent, constraints? }` or `{ text }` → goal;
  creates and activates it.
- `GET /api/scopes/{id}/goals/{goal_id}` → `{ goal, revisions, plans }`
- `PUT /api/scopes/{id}/goals/{goal_id}` body goal fields → user edit (new approved revision)
- `DELETE /api/scopes/{id}/goals/{goal_id}` → `{ deleted }`
- `POST /api/scopes/{id}/goals/{goal_id}/revisions/{n}/approve` → updated goal
- `POST /api/scopes/{id}/goals/{goal_id}/revisions/{n}/reject` → revision
- `GET /api/scopes/{id}/skills` → `{ skills, activeSkillId }`
- `POST /api/scopes/{id}/skills` body `{ name, description?, instructions }` → skill
- `PUT /api/scopes/{id}/skills/{skill_id}` → updated custom skill (400 for builtin)
- `DELETE /api/scopes/{id}/skills/{skill_id}` → `{ deleted }` (400 for builtin)
- `GET /api/scopes/{id}/plans?goalId=` → `{ plans }`
- `GET /api/scopes/{id}/plans/{plan_id}` → plan
- `POST /api/scopes/{id}/plans` body plan JSON → saved plan (validated)
- `DELETE /api/scopes/{id}/plans/{plan_id}` → `{ deleted }`
- `GET /api/scopes/{id}/goal-state` / `PUT .../goal-state` body
  `{ activeGoalId?, activeSkillId? }` → state

Invalid input returns 400 with `{ error }`, unknown scope/record returns 404.

## 5. Agent surface and prompt injection

Tools (registered in `build_registry`, advertised in catalog, allowed in plan mode for reads):
`goal.list`, `goal.get`, `goal.proposeEdit`, `skill.list`, `skill.get`, `plan.list`,
`plan.get`, `plan.upsert`, `plan.delete`. The plan-mode permission policy allows the read tools
and denies mutations.

Shared turn context adds a compact `Goal workspace (project-scoped):` pointer built from
`goal_context`: the `.agents/goals/GOAL.md` path with active goal title/revision (or a prompt to
add one), active skill name/id and `.agents/skills/<slug>/SKILL.md` path, latest plan id and patch
count, pending proposal count, and the rules. Full goal text, skill instructions and patch lists
are not repeated in the prompt; agents read the goal/skill files or call
`goal.get`/`skill.get`/`plan.get` when needed. `runtime_rules` explains the same workflow and
the `.agents/goals/GOAL.md` location to every engine. Built-in, OpenCode and external engines all
receive context through `answer_in_scope`; MCP tools come from the same registry.

## 6. CLI

- `fnscope goal list --path <dir> [--json]`
- `fnscope goal import --path <dir> --file <file> [--json]` (JSON or plain text, activates it)
- `fnscope goal show --path <dir> [--goal-id <id>] [--json]`
- `fnscope goal approve --path <dir> --goal-id <id> --revision <n> [--json]`
- `fnscope goal reject --path <dir> --goal-id <id> --revision <n> [--json]`
- `fnscope skill list --path <dir> [--json]`
- `fnscope skill import --path <dir> --file <file> [--json]`
- `fnscope plan list --path <dir> [--goal-id <id>] [--json]`

## 7. UI

- Top bar adds a Goal button only while an active stored project is selected. With no projects,
  `fnscope` keeps the welcome/New project screen and there is no Goal button or dialog; removing
  the last project closes the Goal workspace. The dialog header names the active project and says
  that goals/skills/plans live inside it while the assistant/operator stay global.
- Goal tab: a folded list of goals showing only each goal's title and plain description, with a
  New goal button (+). Clicking a goal opens the shared `MarkdownPreviewModal` (`AppModal` shell
  with rendered Markdown title, revision/active subtitle, constraints, prior revisions and
  pending proposals as optional children, plus Make active/Edit/Delete actions). New goal/Edit
  swaps the list for the roomy editor with title, Markdown goal editor (Write/Preview tabs) and
  constraints; no form sits under the list. Scanning/stored projects can set goals too; a
  secondary "Paste a goal instead" details section still accepts JSON/plain text.
- Skill tab: a folded list showing only each skill's name and description, with an Add Skill
  button (+). Clicking a skill opens the same `MarkdownPreviewModal` with its instructions and
  Use this skill / Delete skill actions. Add Skill opens an `AppModal` creation form (name,
  description, Markdown instructions) and closes on success; no creation form sits inline.
  Every project skill is saved under `.agents/skills/<slug>/SKILL.md` for agent discovery.
- Plan tab: plans for the active goal, each plan card with skill id, summary and ordered
  patches; patch rows show status, summary, schema ids and draft ids as buttons that open/select
  the corresponding schema or draft; empty state explains prompting the assistant.
- Clickable types: `typeLinks.ts` resolves `string`-like type text to a schema id from the
  scope's schema list (exact id/name, wrappers such as arrays, Promise, optional, unions). In
  `InputsSection`, `OutputsSection` and draft Story input/return tables, matching type labels
  render as buttons with accessible labels/titles; clicking calls `onOpenType` which uses the
  existing schema/draft inspector navigation.
- API client helpers in `ui/src/api.ts` typed through `ui/src/lib/goals.ts` and `lib/types.ts`.
- Filesystem-first replacement: goals and skills are project files edited in the Inspector file
  editor. Opening `.agents/goals/GOAL.md` shows `GoalInspector`: active goal title/revision,
  pending agent revisions with Approve/Reject controls, note, author and rendered Markdown
  preview. Approving writes GOAL.md, updates SQLite and records a Source Control artifact
  change; pending proposals appear in Source Control (`pendingApproval: true`) until approved or
  rejected. Assistant `workspace.write_file`/`patch_file` reject GOAL.md so only
  `goal.proposeEdit` plus human approval can change the goal.

## 8. Non-goals

- No change to the locked five `ViewId` canvas views.
- No automatic editing of a goal by the agent or background mutation of blueprint blocks.
- No global cross-project skill registry; skills are project-scoped with the built-in always
  present.

## 9. Verification

- Store tests for schema-20 migrations (v18 and v19), goal revision lifecycle, agent
  proposal/approval, `.agents/goals/GOAL.md` goal-file sync/cleanup, skill CRUD/builtin
  protection, `.agents/skills` materialization and cleanup, plan validation and forget cleanup.
- Server tests for goal/skill/plan routes and agent context injection + tool proposal.
- CLI parse tests and import smoke.
- UI tests for type resolution, goal API normalization and plan patch helpers.
- `simulate-pre.sh` (design checks on the current tree before implementation – expected red) and
  `simulate-post.sh` (real tests on the implemented tree – expected green).

## 10. Addendum 2027-01-01 — detachable strategy manifest and archived skills

The additive contract lives in `docs/contract/rust-api.md` §64 and the pack
`docs/features/detachable-implementation-strategy/`:

- `.agents/strategy.yaml` is the strict pointer manifest (`StrategyManifest` with
  `new_feature` / `bug_or_gap` routes, required docs, sync_docs and supporting skills).
  It never duplicates skill instructions. A valid project manifest auto-activates unless
  the user explicitly selected another strategy; absent/invalid manifests fall back to the
  built-in default routes while invalid files surface a validation error.
- Bundled built-in skills now include the local `feature-pipeline` (plus
  `PRD-TRD-FORMAT.md` / `IMPL-FORMAT.md`) and `surgical-change` bodies verbatim and the 14
  local dependent skills they reference; they resolve in memory on list/read, and explicit
  materialization writes only the selected skill's `SKILL.md` and companion files.
- `SkillRecord.archived` plus the hidden `.fnscope-archived` folder marker preserve custom
  skills displaced by replacement/detach; they are hidden from active listing/routing/plan
  validation, inspectable via archived listings/get, and explicitly deletable. Builtins stay
  read-only.
- `save_plan` validates `skillId` against the active strategy's route/supporting skills
  (omitted defaults to the `new_feature` route skill); legacy JSON strategies with no routes
  keep the old allowance. The Plan UI exposes the manifest, routes, supporting availability,
  custom manifest form, detach and archived-skill controls; "Ask assistant to plan" selects
  the `new_feature` route skill via goal-state first.
