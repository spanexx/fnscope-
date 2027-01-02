# Concept — Detachable implementation strategy

## What it is

A **strategy** is a small project file at `.agents/strategy.yaml` that points at skills
and says which work uses which one. It does not contain skill instructions; those stay in
the skill folder (`.agents/skills/<slug>/SKILL.md` or a bundled builtin).

```yaml
schemaVersion: 1
id: default-feature-pipeline
name: "Feature Pipeline & Surgical Change"
description: "Default workflow using GRILL, PRD-TRD/IMPL, and doc-synced surgical edits."
routes:
  new_feature:
    skill: feature-pipeline
    required_docs: [GRILL, PRD-TRD, IMPL]
  bug_or_gap:
    skill: surgical-change
    sync_docs: true
supporting_skills: [feature-pipeline, surgical-change]
```

## Routes and precedence

- `new_feature` is the route for new capabilities and multi-patch plans; `bug_or_gap` is
  for drift/bugs and doc-synced surgical edits.
- `required_docs` accepts only `GRILL`, `PRD-TRD` and `IMPL`; `sync_docs` is a boolean.
- Absent manifest → default manifest routes apply and active strategy stays
  `feature-pipeline` (zero-file default).
- Valid manifest → its id auto-activates unless the user explicitly selected another
  known strategy (`set_active_strategy` / `PUT goal-state` / `strategy.select`).
- Invalid manifest → visible validation error; known stored/default strategy applies; the
  invalid manifest never appears as selectable.
- Detach removes the file and falls back to `feature-pipeline`; legacy
  `.agents/strategies/*.json` strategies remain selectable with `source:"legacy"`.

## Bundled skills

The binary bundles the local `feature-pipeline` (SKILL.md + PRD-TRD-FORMAT.md +
IMPL-FORMAT.md) and `surgical-change` bodies verbatim plus the existing local skills they
reference: agent-notify (+ references), caveman, cline-one, drift, execute-pack,
feature-pipeline-review, grill-with-docs (+ FORMAT files), handoff, opensrc,
plain-english-first (+ quick reference), say, situation-awareness, speechspark and tdd
(+ guides). Missing external references (`interconnected-simulation`, `git-flow`,
`typecheck`, `update-backlog`) are not invented. Builtins resolve in memory and are never
materialized by `list_skills`/`get_skill`; explicit `materialize_skill` writes only the
selected skill's `.agents/skills/<slug>/SKILL.md` and companion files; builtins stay
read-only.

## Plan routing and archive lifecycle

When the active strategy has routes/supporting skills, `save_plan`/`plan.upsert` accepts a
skill only when it resolves to an active route or supporting skill; an omitted skill uses
the `new_feature` route skill. The error names the active strategy, allowed skills, routes
and `supporting_skills`. Legacy strategies with no routes keep the old allowance.

Replacing or detaching a manifest never hard-deletes project custom skills. Affected
skills get a hidden `.fnscope-archived` folder marker and `archived:true`; they stay on
disk and in SQLite, disappear from active `skill.list`/routing/validation, and remain
inspectable through archived listings/`get_skill` and explicitly deletable. Removing the
marker unarchives on reconcile; builtins are never archived.

## Endpoints and UI

Store/HTTP details live in `docs/contract/rust-api.md` §64:
`GET /api/scopes/{id}/strategy`, `PUT/DELETE /api/scopes/{id}/strategy`,
`POST .../strategy/validate`, `GET .../skills/archived`; `/api/strategies` carries
`manifest` and `archivedSkills`. The Plan by patch workspace shows routes/required docs/
supporting availability, switches strategies, edits/detaches manifests, inspects/deletes
archived skills, and "Ask assistant to plan" selects the `new_feature` route skill
through goal-state before opening the assistant.
