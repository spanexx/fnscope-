# PRD-TRD — Goal, detachable Concept and per-patch Plan

Date: 2026-12-18
Pack: `goal-concepts`
Route: feature-pipeline (pre-impl simulation in `simulate-pre.sh`, post-impl in `simulate-post.sh`)

## 1. Problem

fnscope starts from an empty blueprint. Nothing records why the project exists, which planning
method the user wants followed, or how the agent intends to get from the goal to schemas, draft
functions and gradual code. The user owns the goal; the agent may only propose edits. The
planning guide must be detachable so the user can replace the shipped concept with their own.
Input/return type labels in the function story must open the referenced model schema.

## 2. Data model (store schema 19, additive)

- `goals(project_id, id, title, intent, constraints_json, revision, created_at, updated_at)`
- `goal_revisions(project_id, id, goal_id, revision, title, intent, constraints_json, status,
  author, note, created_at)`; status `approved | proposed | rejected`; author `user | agent`.
- `concepts(project_id, id, name, description, instructions, created_at, updated_at)`; the
  built-in default is code-owned (`builtin-default`) and merged into every listing.
- `plans(project_id, id, goal_id, goal_revision, concept_id, title, summary, created_at,
  updated_at)`
- `plan_patches(project_id, plan_id, id, position, title, summary, status, schema_ids_json,
  draft_ids_json, depends_on_json)`
- `project_goal_state(project_id, active_goal_id, active_concept_id, updated_at)`

Model types (`fnscope-model`): `GoalRecord`, `GoalRevision`, `ConceptRecord`, `GoalState`,
`PlanPatch`, `PlanRecord`, `GoalContext`; constant `DEFAULT_CONCEPT_ID = "builtin-default"` and
`default_concept()`; `parse_goal_text()` accepts JSON (`title`, `intent`, optional
`constraints`) or plain text (first non-empty line is title, rest is intent).

## 3. Store behaviour

- `create_goal`: validates non-empty title/intent, inserts approved revision 1, activates the
  goal when the project has no active goal.
- `update_goal`: user edit; appends approved revision `max+1`, updates current goal row.
- `propose_goal_edit`: agent only; appends `proposed` revision, never changes `goals`.
- `approve_goal_edit`: flips `proposed` to `approved`, updates current goal fields/revision.
- `reject_goal_edit`: flips `proposed` to `rejected`, leaves goal unchanged.
- `delete_goal`: removes goal, revisions, its plans/patches and clears active state when needed.
- `list_concepts`: built-in first, then custom by creation order. `create_concept`,
  `update_concept`, `delete_concept` (built-in is immutable). Deleting the active concept resets
  active concept to built-in.
- `save_plan`: creates or updates by id; resolves omitted goal from active goal and omitted
  concept from active concept; validates goal/concept existence; validates every patch's
  `schemaIds` and `draftIds` against stored schemas/drafts; validates patch titles, statuses and
  `dependsOn` patch ids; stores ordered patches.
- `goal_context`: active state, active goal, active concept, latest plan for the goal, pending
  proposals, all goals and all concepts.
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
- `GET /api/scopes/{id}/concepts` → `{ concepts, activeConceptId }`
- `POST /api/scopes/{id}/concepts` body `{ name, description?, instructions }` → concept
- `PUT /api/scopes/{id}/concepts/{concept_id}` → updated custom concept (400 for builtin)
- `DELETE /api/scopes/{id}/concepts/{concept_id}` → `{ deleted }` (400 for builtin)
- `GET /api/scopes/{id}/plans?goalId=` → `{ plans }`
- `GET /api/scopes/{id}/plans/{plan_id}` → plan
- `POST /api/scopes/{id}/plans` body plan JSON → saved plan (validated)
- `DELETE /api/scopes/{id}/plans/{plan_id}` → `{ deleted }`
- `GET /api/scopes/{id}/goal-state` / `PUT .../goal-state` body
  `{ activeGoalId?, activeConceptId? }` → state

Invalid input returns 400 with `{ error }`, unknown scope/record returns 404.

## 5. Agent surface and prompt injection

Tools (registered in `build_registry`, advertised in catalog, allowed in plan mode for reads):
`goal.list`, `goal.get`, `goal.proposeEdit`, `concept.list`, `concept.get`, `plan.list`,
`plan.get`, `plan.upsert`, `plan.delete`. The plan-mode permission policy allows the read tools
and denies mutations.

Shared turn context adds a `Goal workspace` block built from `goal_context`: active goal and
revision, constraints, active concept name/description and full instructions, latest plan with
every patch (status, summary, schemaIds, draftIds), pending proposals, and the rule that the agent
plans from the goal and can only propose goal edits. `runtime_rules` explains the same workflow
to every engine. Built-in, OpenCode and external engines all receive context through
`answer_in_scope`; MCP tools come from the same registry.

## 6. CLI

- `fnscope goal list --path <dir> [--json]`
- `fnscope goal import --path <dir> --file <file> [--json]` (JSON or plain text, activates it)
- `fnscope goal show --path <dir> [--goal-id <id>] [--json]`
- `fnscope goal approve --path <dir> --goal-id <id> --revision <n> [--json]`
- `fnscope goal reject --path <dir> --goal-id <id> --revision <n> [--json]`
- `fnscope concept list --path <dir> [--json]`
- `fnscope concept import --path <dir> --file <file> [--json]`
- `fnscope plan list --path <dir> [--goal-id <id>] [--json]`

## 7. UI

- Top bar adds a Goal button opening a modal `GoalDialog`.
- Goal tab: import textarea accepting JSON or plain text (title first line, rest intent), active
  goal display, edit form (new approved revision), goal switcher/activate, history with
  approve/reject on proposed revisions, delete.
- Concept tab: concept cards with built-in/custom badges, active selection (persisted via
  `/goal-state`), import custom concept form (name, description, instructions).
- Plan tab: plans for the active goal, each plan card with concept id, summary and ordered
  patches; patch rows show status, summary, schema ids and draft ids as buttons that open/select
  the corresponding schema or draft; empty state explains prompting the assistant.
- Clickable types: `typeLinks.ts` resolves `string`-like type text to a schema id from the
  scope's schema list (exact id/name, wrappers such as arrays, Promise, optional, unions). In
  `InputsSection` and `OutputsSection`, matching type badges render as buttons with accessible
  labels/titles; clicking calls `onOpenType` which uses the existing schema navigation in App.
- API client helpers in `ui/src/api.ts` typed through `ui/src/lib/goals.ts` and `lib/types.ts`.

## 8. Non-goals

- No change to the locked five `ViewId` canvas views.
- No automatic editing of a goal by the agent or background mutation of blueprint blocks.
- No global cross-project concept registry; concepts are project-scoped with the built-in always
  present.

## 9. Verification

- Store tests for schema-19 migration, goal revision lifecycle, agent proposal/approval, concept
  CRUD/builtin protection, plan validation and forget cleanup.
- Server tests for goal/concept/plan routes and agent context injection + tool proposal.
- CLI parse tests and import smoke.
- UI tests for type resolution, goal API normalization and plan patch helpers.
- `simulate-pre.sh` (design checks on the current tree before implementation – expected red) and
  `simulate-post.sh` (real tests on the implemented tree – expected green).
