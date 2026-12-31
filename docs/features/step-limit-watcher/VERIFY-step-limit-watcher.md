# VERIFY - step-limit watcher

## Automated gates

- `cargo fmt --all -- --check`
- `cargo check -p fnscope-agent -p fnscope-server --tests`
- `cargo test -p fnscope-agent controller -- --test-threads=1`
- `cargo test -p fnscope-server step_guard -- --test-threads=1`
- `npm --prefix ui test`
- `bash ui/build.sh`
- `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`
- `bash scripts/check-culture.sh`

## Evidence to record

- Agent unit/fake-guard tests: pure parser/veto tests and controller tests for
  auto continue, ask user resume, timeout seal, stop, cancel and hard cap.
- Server tests: prompt budget, YES/no-wait, NO/malformed/failure fail-closed,
  loop veto skipping classifier, isolated classifier clone, slow classifier
  timeout, Continue signal resumes once, cancel/timeout/409 cleanup, concurrent
  registry isolation.
- UI tests: review/continued/paused/stopped projection, collapse to one row,
  `continueStepLimit` route/method, Continue button busy/disabled/error source
  assertions.

## Manual/black-box checks

- At a soft boundary YES emits `StepLimitContinued` and the same scope advances.
- At a NO boundary `StepLimitPaused` appears with a Continue button; clicking it
  posts the route, the same scope continues and the card becomes continued.
- Hard cap renders the honest stopped notice without a Continue button.
- Child/annotation/read-only turns still seal at the legacy step limit.

## Out-of-band verification

The orchestrator runs full verify-local and the four-surface install/release
checks; this worktree only runs the targeted checks listed above and leaves the
branch clean for review.
