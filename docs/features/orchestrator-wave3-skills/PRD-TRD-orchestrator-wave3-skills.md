# PRD-TRD — Wave 3 global vs workspace skill resolution

Status: Implemented (Wave 3, 2027-01-02). Contract §70; decision 0014; drift D-156.

## Problem

Project skills live in `.agents/skills/<slug>/SKILL.md` and the per-project `skills` table, while
the orchestrator target needs a user-global skill store, a promotion gate and visible conflict
precedence between global and workspace skills. Before Wave 3 there was no global directory,
table, promotion record or provenance view.

## Requirements

- **Global store (schema 40):** `global_skills` rows and `<store-dir>/skills/<slug>/SKILL.md` files;
  create/list/get/update/delete + disk reconciliation (adopt, edit, prune); built-in names and
  `fnscope-*` slugs reserved.
- **Promotion gate:** propose an active project skill (idempotent pending proposal), approve to
  create/update the global skill with source provenance, reject without writes; no agent tool may
  approve; a different-source same-name/slug global conflict fails approval.
- **Effective precedence:** builtins, global, project; project skill with matching folder slug
  shadows the global skill and produces a conflict entry with both ids and sources; project skill
  is returned once as winner; provenance includes `source`, `shadows`, `sourceProjectRoot`,
  `sourceSkillId`.
- **Resolver integration:** `list_skills`, `get_skill`, active skill resolution, strategy manifest
  skill bindings, `skill.list` and goal context see global skills; project CRUD stays project-only.
- **HTTP API:** global skill CRUD, promotion list/propose/approve/reject, effective-skills route.
- **UI:** `GlobalSkillsPanel` in the Plan tab shows effective sources, conflicts, Promote buttons
  and pending Approve/Reject controls.

## Data model

- `global_skills(id PK, name, description, instructions, source_project_root, source_skill_id,
  created_at, updated_at)`.
- `skill_promotions(id PK, project_root, source_skill_id, name, description, instructions, status
  proposed|approved|rejected, created_at, resolved_at, resolved_global_skill_id)`.
- Store types: `EffectiveSkill`, `EffectiveSkills { skills, conflicts }`, `SkillConflict`,
  `SkillPromotion`.

## Acceptance

1. Creating a global skill writes the file beside the store; disk edits reconcile; delete removes
   both row and folder.
2. Project skill with same slug wins in `effective_skills`, leaves one `Shared Skill` in
   `list_skills`, and reports the global id as shadowed.
3. Propose is idempotent, approval writes a global skill with provenance, rejection writes none; a
   conflicting global from another source blocks approval.
4. HTTP routes and UI panel build/check/test clean; full `verify-local.sh` passes.
