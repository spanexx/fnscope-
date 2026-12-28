---
name: modular-blackbox-coding
description: "Implement one black-box module at a time in fnscope with a locked contract, disjoint file ownership and behavior-preserving verification. Use for single-module refactors, recursive-improvement waves, and work that must not leak edits into sibling modules."
---

# Modular black-box coding (fnscope)

## Rule

Work on **one module at a time as a strict black box**. Lock its contract,
touch only its file set, verify observable behavior, then report the handoff.
Do not inspect or rewrite sibling module internals to make your module pass.

## When to use

- Implementing a module slice from `blackbox-module-planning`.
- A recursive-improvement wave that moves or splits a domain (for example
  `watchers` or `ui/src/lib` helpers).
- Small/local models that benefit from tight context and explicit interfaces.

## Steps

1. **Lock the target module.** State the module name/path, single
   responsibility, public facade, inputs, outputs, invariants, errors, owned
   state and the exact files you may edit. Refuse edits outside the boundary
   unless the user or orchestrator approves the contract change.
2. **Contract before body.** For fnscope:
   - Rust: keep `docs/contract/rust-api.md` names/types; expose the same
     `pub` items from `mod.rs`/crate root; add `///` comments on public items.
   - UI: keep `index.ts`/imported exports and `data-*`/aria selectors stable;
     pure helpers stay DOM-free; components render existing behavior.
   - JSON/routes/schema/storage remain byte-compatible. New behavior requires
     a separate feature decision, not a hidden refactor.
3. **Opaque dependencies.** Import only declared facades or narrow props/types.
   Use existing fixtures (temp DB, sample_app, mock LLM) rather than reaching
   into another module's private files.
4. **Implement only the body.** Move code with its comments and tests; avoid
   speculative abstractions, cross-cutting rewrites or unrequested renames.
   Update the modularity debt manifest only for files this slice actually
   changes/shrinks. Keep every new file under the 450-line hard cap (target
   300–350).
5. **Verify against the contract.**
   - smallest targeted test first;
   - `node --test ui/scripts/test-lib.mjs`, `node ui/scripts/check-ui.mjs`,
     `bash ui/build.sh` when UI changed;
   - `cargo fmt --all -- --check` and targeted/full Rust tests when crates
     changed;
   - `bash scripts/check-culture.sh` and `bash scripts/check-modularity.sh`;
   - for UI/routes/server-runtime changes, run the `fnscope-browser-test` lane
     with a fresh temp DB + mock LLM and assert DOM, API, network and console;
   - record real outputs in the goal ledger and update `docs/concepts` or
     feature docs when a documented path changes.
6. **Critic handoff (recursive improvement).** Before stacking, hand the diff,
   module contract, ledger entry and browser evidence to 2–3 read-only critics.
   When the user says to inherit the current model, all subagents use the
   current session model explicitly. Fix P0/fixable P1 findings before commit;
   never merge to trunk yourself.
7. **Report the handoff.** List files moved/created/deleted, public exports
   unchanged/added, tests run with results, browser evidence, modularity debt
   delta, remaining risks and follow-up slices for neighboring modules.

## Gotchas

- Do not widen a module interface to fix a caller; propose the contract change
  first.
- Do not move unrelated code while relocating a domain; one job per wave.
- Do not leave duplicate canonical implementations behind during a move;
  compatibility shims re-export the moved module and are removed on schedule.
- Do not treat "it compiles" as proof; run the smallest behavior test and the
  gate relevant to the changed surface.
- Clean up temporary servers, ports, logs and scratch test directories.
