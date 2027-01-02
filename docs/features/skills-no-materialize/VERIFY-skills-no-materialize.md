# VERIFY — skills list/read without builtin materialization

Pack: `skills-no-materialize`
Date: 2027-01-02

## Checks

- [x] `list_skills`/`get_skill` on a project without `.agents/skills` creates no
      `.agents` directory and no `.fnscope-owner`/`SKILL.md` files.
- [x] `get_skill` for `builtin-default`, `fnscope-cli`, `fnscope-mcp`,
      `fnscope-code`, `feature-pipeline` and `tdd` returns in-memory builtins without
      touching the filesystem.
- [x] `effective_skills` keeps all builtin entries available in memory.
- [x] `materialize_skill("tdd")` writes only the `tdd` folder and companions; other
      builtins stay absent.
- [x] `cleanup_materialized_builtin_skills` removes owned builtin files and companion
      files, preserves user-edited `SKILL.md`/companions, and leaves unmarked folders.
- [x] Updated old tests that expected automatic builtin materialization.
- [x] `tests/fixtures/sample_app` has no `.agents` or `.fnscope` artifacts in the
      worktree; browser/smoke/simulate lanes use a scratch copy.

## Gate status

Focused Rust tests and full gates are run by the orchestrator (agents never run
cargo in this stack); `bash scripts/check-culture.sh` and
`bash scripts/check-modularity.sh` are run from the delegated worktree.
