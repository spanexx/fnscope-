# 0002 - Split the agent controller and turn runner by job

Status: accepted 2026-12-12.

## Context

The ReAct controller had grown to 1581 lines in one file: contracts, the loop,
two control tools (`tools.discover`, `todo_write`), task-tail injection, action
labels, mutation detection, the loop guard and 650 lines of tests. The server
turn runner was 1165 lines with the sink, child harness and tests inline. This
violated the repo rule that a module knows only its own job and made review and
navigation hard.

## Decision

- `crates/fnscope-agent/src/controller/` is split into `mod.rs` (loop only),
  `contract.rs`, `discovery.rs`, `tasks.rs`, `labels.rs`, `guard.rs` and
  `tests.rs`.
- `crates/fnscope-server/src/agent/run/` is split into `mod.rs`, `sink.rs`,
  `child.rs` and `tests.rs`.
- Every new file gets a module doc and every item a purpose comment.
- No behavior changes in the split commit; the same tests must pass before and
  after.

## Why

One file owning the loop, control tools, display labels and policy hides
coupling. A reader cannot tell which rules belong to the agent contract and
which are server wiring. The split makes each seam explicit, keeps the loop
readable, and lets a future change touch only its own module.

## Consequences

- More files, but each has one reason to change.
- `controller/mod.rs` still owns the loop; control tools are still inline
  branches there. A follow-up can promote them to `control.rs` if the loop grows
  again.
- The public surface is unchanged: `crate::controller::{run, ...}` still works.
