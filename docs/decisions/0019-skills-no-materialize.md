# 0019 - Builtin skill list/read stays read-only in memory

Status: accepted 2027-01-02.

## Context

`Store::list_skills` and `Store::get_skill` wrote all 20 built-in skills into every
project under `.agents/skills/<slug>/` (52 files, companion docs and
`.fnscope-owner` markers), dirtying user repositories and the tracked
`tests/fixtures/sample_app` fixture whenever skills were listed or read.

## Decisions

- `list_skills` and `get_skill` resolve built-ins in memory (`builtin_skill`,
  `builtin_skills`, `effective_skills`) and never write project files.
- Explicit materialization is retained as `Store::materialize_skill(root, skill_id)`
  and writes only the selected skill plus its bundled companions.
- Cleanup is explicit via `Store::cleanup_materialized_builtin_skills(root)` and
  removes only files in builtin folders whose `.fnscope-owner` digest matches fnscope
  content, preserving user-edited/unowned files and user-added companions.
- Browser/test lanes open a scratch copy of `sample_app` so the tracked fixture stays
  clean.

## Why

Read operations must not mutate user repositories; explicit selected-skill writes
still let external coding agents discover a chosen skill without recreating the
20-skill bloat, and ownership-marker cleanup avoids deleting user edits.

## Consequences

- Projects with no `.agents/skills` remain untouched after list/read.
- Existing materialized builtins can be cleaned safely on demand; list/read never
  auto-delete user files.
- Contract §46/§63, affected feature docs and drift D-161 record the amended surface.
