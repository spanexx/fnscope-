---
name: recursive-improvement
description: "Fnscope quality-ratchet loop: plan one black-box module slice, implement it, prove behavior with automated gates and the fnscope-browser-test lane, then spawn independent critics before stacking the next wave. Use for modularization and behavior-preserving improvements."
---

# Recursive improvement (fnscope)

This is the fnscope adaptation of the general recursive-improvement loop. It
pairs the `goal` driver with `blackbox-module-planning`,
`modular-blackbox-coding` and the mandatory `fnscope-browser-test` lane.

## Precedence and load order

`AGENTS.md` and locked contracts > Goal Contract > `goal` >
`recursive-improvement` > planning/coding skills. Stop and surface a conflict
instead of weakening a gate or changing behavior inside a refactor.

Read `docs/concepts/modularity.md` and the touched feature pack before editing.
Subagents must use the current session model when the user requires it.

## Wave loop

1. **Anchor.** Re-read the goal contract, ledger, modularity debt manifest and
   current branch state. Work only in an isolated worktree.
2. **Scout.** Identify the highest-leverage next module slice (watcher first,
   then other domains including `ui/src/lib`). Record inventory and baseline.
3. **Plan.** Produce the module card, black-box contract, dependency DAG,
   disjoint file set and the smallest behavior checks.
4. **Isolate.** Keep one writer per file set. Do not overlap parallel workers.
5. **Act.** Move/extract one cohesive module slice with behavior unchanged;
   update compatibility facades and modularity debt ratchet.
6. **Verify locally.**
   - Scoped tests and build first.
   - Full project gates before commit:
     `cargo fmt --all -- --check`,
     `cargo test --workspace -- --test-threads=1`,
     `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`,
     `node --test ui/scripts/test-lib.mjs`,
     `bash scripts/check-culture.sh`,
     `bash scripts/check-modularity.sh`.
7. **Browser lane (mandatory for UI/routes/runtime).** Run
   `fnscope-browser-test` with a fresh temp DB and mock LLM: lock HKCs first,
   assert DOM + API + network + clean console, capture failures, fix, rebuild,
   restart server, rerun. Record evidence in the ledger.
8. **Critics.** Spawn 2–3 read-only critic subagents in parallel (models set
   exactly as the user directs; default inheritance for this repo is the
   current session model). Every critic must run at least one live runtime
   probe and use the required verdict format. Rank P0/P1/P2 findings; do not
   stack red or leave fixable P0/P1 open.
9. **Stack.** Commit the verified slice, push a chained PR, and update the goal
   ledger (wave, branch/PR, gates, browser facts, critic verdicts, next slice).
   Never merge to `main` yourself; stop at the human merge gate.

## Critic roles

- **Behavior & Experience** — live browser/DOM/API flow, feedback, friction.
- **Metrics & Efficiency** — counts, bundle/line debt, latency, output accuracy
  cross-checked against raw data.
- **Reliability & Edge Cases** — adversarial invalid input, cancellation, state
  consistency, persistence/restart, cleanup.

Each critic reports: verdict PASS/FAIL, exact runtime test commands, observed
metrics, ranked findings with evidence, and the smallest next fix.

## Definition of done for a modularization wave

- One module slice moved/split with public behavior identical.
- All automated gates green, browser lane clean, modularity debt reduced and
  ratchet manifest updated.
- 2–3 critic verdicts recorded; no P0 or fixable P1 remains.
- Goal ledger updated; PR stacked; human merge gate requested.
