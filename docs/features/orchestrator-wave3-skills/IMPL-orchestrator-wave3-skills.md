# IMPL — Wave 3 global vs workspace skill resolution

Status: Implemented (Wave 3).

## Store

- `crates/fnscope-store/src/store/global_skills.rs`: structs `EffectiveSkill`, `SkillConflict`,
  `EffectiveSkills`; `Store::{global_skills_dir, list_global_skills, get_global_skill,
  create_global_skill, update_global_skill, delete_global_skill}`.
- `crates/fnscope-store/src/store/global_skills_reconcile.rs`: disk reconciliation, file
  write/remove helpers and global row/provenance lookups (`find_global_skill_in`,
  `global_skill_rows_in`, `global_skill_exists_in`, `global_skill_provenance_in`).
- `crates/fnscope-store/src/store/effective_skills.rs`: `Store::effective_skills` precedence and
  conflict resolution; `list_skills`/`get_skill`/`find_skill_in` and `skill_adoption` active-skill
  preservation include global rows; strategy manifest bindings resolve globals.
- `crates/fnscope-store/src/store/skill_promotions.rs`: `SkillPromotion` and propose/list/get/
  approve/reject methods; approval enforces provenance and writes the global skill.
- `schema.sql`: `global_skills` and `skill_promotions`; `STORE_SCHEMA_VERSION = 40`; schema tests
  moved to 40.

## Server

- `crates/fnscope-server/src/goals_parts/global_skill_routes.rs` mounted through
  `goals::strategy_router`: global CRUD, promotions, scope-scoped propose, approve/reject and
  `GET /api/scopes/{id}/effective-skills`.

## UI

- `ui/src/goals/globalSkills.ts`: HTTP/normalization helpers for effective skills, conflicts and
  promotions plus `skillSourceLabel`.
- `ui/src/goals/GlobalSkillsPanel.tsx`: effective skill list with source badges, conflict warnings,
  Promote buttons and pending promotion Approve/Reject; mounted in `PlanTab.tsx`.
- `ui/scripts/test-lib.mjs`: normalization/provenance test.

## Verification

`cargo test -p fnscope-store --lib tests::part30`, full `verify-local.sh`, UI check/tests and
surface install/check are recorded in `VERIFY-orchestrator-wave3-skills.md`.
