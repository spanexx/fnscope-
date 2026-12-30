---
name: surgical corrections stack
description: Deliver a user-thrown batch of random surgical UI/feature corrections as one serial stacked-PR session: worktree per correction, docs/drift/ledger, browser evidence, critics, merge, four-surface install, release, and cleanup.
---

# Surgical Corrections Stack

Use this skill when the user throws a series of ad-hoc corrections or bugs during a session
and expects each one fixed, verified, stacked, merged, installed on all surfaces, and released
without waiting for repeated prompts. It combines `goal`, `stacked-delivery`, `orchestrator`,
`recursive-improvement` and `fnscope-browser-test`.

## Session contract (lock first)

1. Read `AGENTS.md`, `docs/contract/rust-api.md`, `docs/concepts/modularity.md`, and the
   affected `docs/features/<pack>/` files.
2. Record the goal contract in `.reports/goal-<slug>.md`:
   - Outcome, numbered corrections (exact user wording/meaning), acceptance evidence.
   - Explicit human-gate waivers (for example "merge/install/release after local gates").
     Never treat a waiver as permission to merge or tag a red tree.
   - Stack plan (branch name per item, base branch, PR number once opened).
   - Iteration ledger: one entry per change with action, verification commands/results,
     verdict, and next step.
3. Re-read the relevant code and screenshots before editing. If the user reports a visual
   problem, inspect the actual DOM/computed styles or Tauri window behavior instead of guessing.

## Working rules

- One worktree per logical job, outside the main tree (for example under a superpowers
  worktrees directory). Never edit `main` directly while a stack is in progress.
- Or only for docs/skills/release bookkeeping after the stack is merged.
- One logical change = one commit. Conventional prefix (`feat`, `fix`, `docs`, `test`,
  `refactor`, `chore`), subject says what changed.
- Rebuild tracked `ui/dist` in the same worktree when `ui/src` changes. Confirm `bash
  ui/build.sh` leaves no unexpected diff beyond the rebuilt assets.
- Update the feature pack PRD-TRD/IMPL/VERIFY and append a real `docs/drift.md` entry
  (`D-N` table row + `Resolved` paragraph with evidence) for every behavior/doc gap.
- When a capped file shrinks, tighten `scripts/modularity-debt.txt`; never exceed the 450-line
  hard cap. Split a file instead of creeping over it.
- Delegated same-model subagents are allowed only on disjoint files. Subagents implement
  source/tests and commit locally; the orchestrator writes docs/drift/ledger, reviews the diff,
  runs gates and integrates. A rejected critic must not be ignored: fix P0/P1 and fixable P2s
  before release.
- Never delete user untracked files. If release tooling requires a clean tree, stash untracked
  files with `git stash push -u -m "<label>"` and restore them afterwards.

## Per-correction loop (serial, stacked)

1. **Branch/worktree**: create branch from the previous correction branch (or `main` once a
   new chain starts). Open a PR after the first push using the previous branch as base.
2. **Implement minimal surgical fix**:
   - Preserve locked contract names and JSON schemas; additive fields/routes only.
   - Prefer small extracted components/modules over growing capped files.
   - Keep the user's explicit wording in mind (for example "no buttons", "no glow",
     "input inside the folder", "click-away saves").
3. **Unit/source tests**: add assertions beside the change in `ui/scripts/test-lib.mjs` or
   Rust `#[cfg(test)]`; update tests that asserted removed UI/behavior.
4. **Local gates before every commit/push**:
   - `npm --prefix ui test`
   - `npm --prefix ui run check` (and `npm --prefix ui run check:source` while iterating)
   - `bash ui/build.sh`
   - `bash scripts/check-culture.sh`
   - `bash scripts/check-modularity.sh`
   - Rust touched: `cargo fmt --all -- --check` and targeted `cargo test -p <crate> <filter> -- --test-threads=1`
   - Desktop touched: `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check`,
     `node scripts/check-desktop-acl.mjs`, and Tauri `cargo check` (Windows cross target if
     WebKitGTK is unavailable).
5. **Commit/push/PR**: stage explicit paths, commit, push, open PR against the previous
   branch. Link the chain with `gh stack link <pr numbers...>` when available.
6. **Browser lane (mandatory for UI/routes/runtime)**:
   - Build a fresh server binary from the worktree, start it detached on a fresh temp DB
     outside the repo, with a local mock LLM if assistant flows are involved.
   - For WSL + Windows browser add `FNSCOPE_NO_OPEN=1` and
     `FNSCOPE_ALLOW_REMOTE_TERMINAL=1` when terminal routes are exercised.
   - Verify the served `ui_hash` / bundle includes the new code. Kill stale servers on the
     same port first; an old process can silently serve an old UI.
   - Assert DOM selectors, API/network status, computed styles for visual claims (glow,
     widths, z-index), click/open navigation, blur/Enter/Escape behavior, and
     `browser.console({ level: "error" })` clean in a fresh tab.
   - Save relevant screenshots under `.reports/surgical-corrections/` with descriptive names;
     replace stale screenshots when UI changes.
7. **Critics** (for waves or before final merge): spawn 2-3 read-only same-model critic
   subagents (Behavior & Experience, Metrics & Efficiency, Reliability & Edge Cases). Require
   a live runtime probe and the fixed verdict format: `VERDICT`, `RUNTIME PROBES`, metrics/
   evidence, ranked P0/P1/P2 findings with smallest next fix. Fix actionable findings in the
   same branch and rerun gates/browser.

## Stack integration and release

Only after the branch tree is green:

1. **Run the full local CI replica on the top branch/main before merging/tagging** (this is
   where hidden CI failures are caught):
   - `bash ui/build.sh && git diff --exit-code -- ui/dist`
   - `node ui/scripts/check-ui.mjs --self-test`
   - `npm --prefix ui test`
   - `cargo fmt --all -- --check`
   - `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check`
   - `cargo test --workspace`
   - `bash scripts/check-culture.sh --self-test && bash scripts/check-culture.sh`
   - `bash scripts/check-modularity.sh --self-test && bash scripts/check-modularity.sh`
   - `bash scripts/check-release-notes.sh --all`
   - `bash scripts/check-changelog.sh --all`
   - `node scripts/check-desktop-acl.mjs`
   - Desktop Rust change: `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml`
     (or the Windows target in WSL).
2. **Merge the stack**: `gh stack merge <top-pr-or-stack-number> --yes --merge` or merge PRs
   in order; fast-forward local `main` (`git pull --ff-only origin main`).
3. **Release patch/next version**:
   - Write `docs/releases/vX.Y.Z.md` from `docs/releases/TEMPLATE.md` (mandatory headings and
     >400 bytes; no placeholders).
   - Add a `## vX.Y.Z` section to `CHANGELOG.md` (>400 bytes, bullets).
   - Update docs/drift/ledger with final facts; commit.
   - Stash user untracked files if needed, run `bash scripts/release.sh X.Y.Z`, then
     `git push origin main --follow-tags`.
   - Wait for Release and Desktop workflows to succeed; if CI fails, inspect the exact job
     step, fix locally, rerun failed jobs only after verifying the fix; record flaky failures
     honestly (rerun is not a fix, but Windows PTY tests can intermittently time out).
4. **Deliver all four surfaces**:
   - WSL CLI: `cargo install --path crates/fnscope-cli --locked --force --root ~/.local`.
   - Desktop workflow artifacts: `gh run download <desktop-run-id> -n cli-windows-x64 -D <tmp>`
     and `-n desktop-windows-x64`; install Windows CLI with
     `bash scripts/install-windows-cli.sh <tmp>/cli/fnscope.exe`; silently install the NSIS
     installer (`fnscope_<version>_x64-setup.exe /S`) after closing `fnscope-desktop.exe`.
   - Verify browser bundle, WSL CLI, Windows CLI and Tauri desktop stamps with
     `bash scripts/check-surfaces.sh`; require `SURFACES_OK`. Launch the Tauri app and confirm
     the process responds. Verify detached/panel UI paths in the real desktop app when the
     change touches Tauri window creation.
5. **Cleanup**:
   - Stop servers/mock processes started in the session and remove temp DB/log/artifact dirs.
   - Restore any stashed untracked user files.
   - Remove worktrees created for the session (`git worktree list`, check status, then
     `git worktree remove --force <path>` and `git worktree prune`); never remove the main tree
     or another agent's worktree outside this session's ownership.

## Pitfalls learned in practice

- **Desktop rustfmt and ACL**: the Rust `apps/desktop/src-tauri` workspace is separate; always
  run its rustfmt check and `node scripts/check-desktop-acl.mjs`. The ACL scanner requires
  `#[tauri::command]` directly followed by attributes/fn it recognizes; keep `#[allow(...)]`
  before `#[tauri::command]` if present.
- **Tauri detached windows**: creating a native panel window through a custom synchronous
  Rust IPC command can produce a titled blank webview. Use Tauri's async-safe
  `plugin:webview|create_webview_window` path with native decorations (default on) for OS
  minimize/maximize/close; verify content actually loads in the installed app.
- **Chrome duplication**: remove both floating `DetachablePanel` outer headers and inner
  duplicate close/detach/float controls via a shared floating-context, and keep only content
  toolbars.
- **Explorer state**: use persistent per-scope expansion/scroll state; on first load only
  (uninitialized state) expand function-bearing files/selected ancestors so the function
  signature layer exists, while later returns honor collapse/scroll. Never auto-scroll on
  mount when `selectedId` is unchanged.
- **Inline inputs**: no duplicate header text; plain line border with no accent glow/ring;
  Enter commits, Escape cancels, blur commits non-empty changed names and vanishes empty or
  unchanged names.
- **One search**: one Explorer search field should show functions plus file-content matches;
  do not leave a separate Repository search button in the sidebar.
- **Stacked rebases**: when rebasing a branch with a rebuilt `ui/dist`, conflict in generated
  assets is expected; take either side, continue, rebuild UI, test, then amend/push.
- **Polling stale servers**: kill old background fnscope servers before browser tests; check
  `/api/health` `ui_hash` matches the new build and grep the served `app.js` for new strings.
- **CI red on release commit**: run the local CI replica including desktop fmt/ACL and workspace
  tests before tagging; if a test flakes in CI, capture the exact failed test/log, rerun the
  failed job, and ensure all jobs finish green.
