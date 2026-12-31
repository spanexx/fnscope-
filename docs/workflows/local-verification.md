# Local verification before push

Every push must be backed by a successful local run of the exact CI `Verify` job. This is
mechanically enforced: `.githooks/pre-push` refuses to push unless the worktree has a
`fnscope-local-verify` stamp whose tree hash matches `HEAD^{tree}` and tracked changes are clean.

## Required sequence

1. Commit the change first. The stamp is tied to the committed tree, not to working-tree edits.
2. Run `bash scripts/verify-local.sh` from the worktree being pushed.
3. Wait for `LOCAL_VERIFY_OK`. The script installs the pre-push hook, rebuilds `ui/dist`, checks
   `git diff --exit-code -- ui/dist`, runs UI checks/tests, rustfmt for the workspace and desktop,
   `cargo test --workspace`, culture and modularity gates, release-note and changelog checks, the
   desktop ACL check, and the Tauri crate check when desktop files changed.
4. Push normally. The hook only allows a push when the stamp matches the pushed `HEAD`.

If a commit is amended, a file changes, or `ui/dist` is rebuilt, the tree changes and the stamp
becomes stale: re-run `bash scripts/verify-local.sh` before pushing. Never use
`git push --no-verify`; `scripts/check-culture.sh` verifies that the hook and script are present.

The hook is shared by all worktrees through the repository's common hooks directory. Install it
manually with `bash scripts/install-git-hooks.sh` when setting up a clone; `verify-local.sh` also
installs it automatically.
