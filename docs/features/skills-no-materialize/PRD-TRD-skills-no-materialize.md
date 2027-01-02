# PRD-TRD — skills list/read without builtin materialization

Pack: `skills-no-materialize`
Date: 2027-01-02
Contract: `docs/contract/rust-api.md` §46 and §63 (amended)

## Problem

`Store::list_skills` looped over all 20 `builtin_skills()` and wrote each one to
`<project>/.agents/skills/<slug>/`, and `Store::get_skill` wrote a builtin before
returning it. Every skill list/read dirtied the project with built-in folders,
companion files and `.fnscope-owner` markers, including `tests/fixtures/sample_app`.

## Behavior

- `list_skills` and `get_skill` are read-only for built-ins: no `write_skill_file`,
  no `create_dir_all`, no `.fnscope-owner` writes during list/read.
- Calling `list_skills` or `get_skill` on a project with no `.agents/skills` leaves
  the project filesystem untouched.
- Built-ins remain resolvable in memory through `builtin_skill`, `builtin_skills`,
  `effective_skills`, `skill.list`, `skill.get`, `/api/scopes/{id}/skills` and the UI.
- Explicit `Store::materialize_skill(root, skill_id)` writes only the selected skill
  (`SKILL.md` plus exact bundled companion files for bundled skills), never all built-ins.
- Explicit `Store::cleanup_materialized_builtin_skills(root)` removes builtin files
  only when the folder's `.fnscope-owner` digest matches `SKILL.md` and preserves
  user-edited/unowned files and user-added companions.
- Custom skill create/update/delete keep their existing disk-first materialization.
- Browser/test lanes open a scratch copy of `tests/fixtures/sample_app`.

## Tests

- `list_and_get_skills_leave_filesystem_untouched_for_builtins` (store part09).
- `explicit_materialization_writes_only_the_selected_builtin_skill` (store part09).
- `cleanup_preserves_user_edited_builtin_files_and_folders` (store part09).
- Updated `skills_are_materialized_under_agent_skills_folder_and_cleaned_up` (custom
  skills only) and strategy manifest test (list/read no builtin files, selected
  materialization writes only feature-pipeline + companions).
