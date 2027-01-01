# 0014 - Wave 3 global vs workspace skill resolution

Status: accepted 2027-01-02.

## Context

Wave 2 delivered the persistent daemon and client attach, but the orchestrator master spec still
had no user-global skill store, no promotion gate, no global-vs-project precedence/provenance and
no conflict UI (docs/orchestrator-master-spec.md:157-160,306,336). Project skills were only
`.agents/skills/<slug>/SKILL.md` + project `skills` rows.

## Decisions

- Schema 40 adds `global_skills` and `skill_promotions`; global skills materialize beside the
  per-user store at `<store-dir>/skills/<slug>/SKILL.md` and reconcile disk edits.
- Effective resolution is builtin < global < project by folder slug; project winners report
  shadowed global ids in `EffectiveSkills.conflicts`; global entries carry promotion provenance.
- Promotion is an explicit user gate: propose (idempotent while pending), approve (writes global
  with provenance, rejects different-source conflicts) or reject (no global write); no agent tool
  approves.
- Existing `list_skills`, `get_skill`, active-skill resolution, strategy bindings, `skill.list`
  and goal context include globals; project CRUD stays project-only.
- Additive HTTP routes expose global CRUD, promotion list/propose/approve/reject and
  `/api/scopes/{id}/effective-skills`; the Plan tab mounts `GlobalSkillsPanel` for provenance,
  conflicts and pending approvals.

## Why

Global instructions can change every project's behavior, so promotion must be explicit and
auditable, while the project must still be able to own and shadow a global skill. Keeping the
existing project skill API additive avoids breaking project-level file ownership and tests.

## Consequences

- Schema version moves 39 -> 40 in place; existing databases gain the two tables.
- `fnscope skill list`/goal context/strategy validation can surface global skills alongside
  project and built-in skills; global CRUD is separate from project CRUD.
- Per-worker skill mix, global strategy manifests and cross-machine sync remain Wave 4+.
