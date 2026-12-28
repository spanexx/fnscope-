---
name: blackbox-module-planning
description: "Plan fnscope modular architecture with black-box boundaries, single-responsibility modules, dependency DAGs and explicit contracts before moving code. Use when decomposing a domain, shrinking legacy god files, or preparing a behavior-preserving refactor for recursive-improvement waves."
---

# Black-box module planning (fnscope)

## Purpose

Decompose the system into isolated modules that each do **one job** and talk to
each other through explicit contracts. A module is a black box to its callers:
they know its public facade, inputs, outputs, invariants and failure modes, not
its private files or data structures.

Planning happens before implementation. Read `docs/concepts/modularity.md` and
`AGENTS.md` first; `docs/contract/rust-api.md` remains the locked behavior
contract.

## When to use

- A file mixes unrelated responsibilities, or exceeds the modularity budget.
- A domain is scattered across generic buckets such as `ui/src/lib/`.
- A feature is being prepared for parallel, disjoint implementation waves.
- Auditing circular dependencies, shared mutable state or implicit god modules.

## Fnscope module rules

1. **One reason to change.** A module owns one domain responsibility (watcher
   countdown presence, watcher verdict parsing, schema layout, terminal IO, …).
   If a file needs the word “and” to describe its job, split it.
2. **Black-box facade.** Rust modules expose `mod.rs`/`lib.rs` re-exports; UI
   domains expose `index.ts`. Callers import the facade, not private subfiles.
   Existing callers keep working through compatibility re-exports while a
   domain moves.
3. **Dependency DAG.** Domain modules depend on lower-level modules or explicit
   adapters, never on sibling internals. Mend a cycle with an event, queue,
   callback or adapter seam — not by reaching across.
4. **Narrow contracts.** Public functions/types carry `///` or doc comments
   explaining why. Return typed results and explicit errors; keep side effects
   and state ownership in the contract.
5. **Tests travel with the module.** Pure rules are DOM-free and unit-tested.
   Router/UI behavior is proven by `test-lib.mjs`, UI checks and the
   `fnscope-browser-test` lane.
6. **Behavior is frozen.** Refactors preserve exported names, signatures, JSON,
   selectors, routes and persistence. No behavior change hides inside a move.
7. **No dumping-ground utilities.** A new shared helper needs at least two
   real module owners and a narrow cross-cutting purpose. Domain logic goes in
   its domain directory, not `ui/src/lib` or server `lib.rs`.
8. **Budget.** Target ≤300–350 lines per source file; the CI ratchet enforces a
   450-line hard cap with a debt manifest that may only shrink. Tests may be
   split by concern too.
9. **One module per slice.** A recursive-improvement wave moves one module or
   one cohesive domain cut. Disjoint file sets only for parallel workers.

## Planning steps

1. **Baseline first.** Run the smallest relevant tests and record current green
   evidence. Never start by changing behavior.
2. **Inventory.** List files, line counts, inbound/outbound imports, data owned
   and side effects. Separate production files from tests and generated assets.
3. **Carve boundaries.** Group by one responsibility. Split mixed I/O, parsing,
   rendering, state, persistence and policy. Name each module by domain, not by
   file type (`watchers/rules`, `terminal/formatters`, not `misc`).
4. **Draw the DAG.** List caller -> callee edges and reject cycles. State which
   existing facade/re-export keeps callers unchanged during migration.
5. **Draft contracts.** For each module write: purpose, public facade, inputs,
   outputs/types, error taxonomy, side effects, owned state, explicit non-goals.
   Do not prescribe internal file algorithms in the public contract.
6. **Plan seams and fixtures.** Identify pure helpers, fake transports, temp
   sqllite/scope fixtures, mock LLM endpoints and the browser-lane scenarios
   that prove the module's observable behavior.
7. **Sequence leaf-first.** Land low-dependency modules first, then domain
   containers/facades, then delete legacy shims once callers migrate. Each wave
   updates the modularity debt manifest and records a goal-ledger iteration.
8. **Ratchet enforcement.** The CI gate `scripts/check-modularity.sh` fails new
   oversized/misplaced files, stale debt entries and forbidden boundary moves.
   A planned module is not done until the gate and full behavior checks pass.

## Output template

```markdown
## Module card: <path/name>
- Responsibility: <one sentence>
- Facade: <exports/callers use>
- Inputs / outputs: <contract>
- Invariants / errors / side effects: <...>
- Owns state / deps: <...>
- Non-goals: <...>
- Tests: <units + browser scenario>
- Migration slice: <from -> to; shim removal condition>
```

Include the dependency DAG, disjoint file ownership, baseline debt delta and
the smallest validation command for each slice.

## Gotchas

- Do not design internal algorithms in the public contract.
- Do not leave a 1,000-line legacy file untouched while creating tiny modules
  around it; shrink or delete it as part of a wave.
- Do not use re-export shims as permanent hiding places; record their removal.
- Do not create shared mutable state; pass ownership or narrow handles.
- Do not weaken or rewrite tests to make a move pass.
