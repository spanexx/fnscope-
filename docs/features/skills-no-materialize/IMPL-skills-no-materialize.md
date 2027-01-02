# IMPL — skills list/read without builtin materialization

Pack: `skills-no-materialize`
Date: 2027-01-02

## Changes

- `crates/fnscope-store/src/store/skills.rs`: removed the builtin write loop from
  `list_skills` and the builtin write branch from `get_skill`; builtins return from
  `builtin_skill`/`effective_skills` in memory.
- `crates/fnscope-store/src/store/skill_materialization.rs` (new): owns
  `Store::materialize_skill(root, skill_id)` (selected-skill write) and
  `Store::cleanup_materialized_builtin_skills(root)` (owned-only cleanup preserving
  user files/companions); registered in `store/mod.rs`.
- `crates/fnscope-store/src/tests/part09.rs` and `part22.rs`: replaced automatic
  builtin-materialization assertions and added regression/cleanup tests.
- `scripts/smoke-server.sh`, `.agents/skills/fnscope-browser-test/SKILL.md`,
  `docs/features/{blueprint-project,schema-model,fnscope-base}/simulate.sh`: open a
  scratch copy of `tests/fixtures/sample_app` instead of the tracked fixture.
- Updated contract §46/§63, affected feature docs/concepts, master spec, system-store
  pack, drift D-161 and decision 0019.

## Non-goals

- No schema change; no new HTTP route or UI control.
- No automatic deletion of materialized builtins on read (explicit cleanup method only).
