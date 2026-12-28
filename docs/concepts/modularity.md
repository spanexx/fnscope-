# Concept — Black-box modularity

## The problem this concept solves

fnscope grew by adding features where they were easiest to reach. Server route
handlers, assistant streaming, OpenCode sidecar glue, watcher rules and UI
helpers accumulated in `lib.rs`, `assistant.rs`, `opencode.rs`, `App.tsx`,
`AssistantProvider.tsx`, `api.ts` and the flat `ui/src/lib/` directory. A file
that owns persistence, transport, parsing, policy and rendering cannot be
changed safely in isolation, cannot be assigned to disjoint parallel work, and
forces every change to load the whole system.

The session-runtime split (`crates/fnscope-server/src/session/`) and the
watcher split (`crates/fnscope-server/src/watchers/` plus `ui/src/watchers/`)
are the first applications of this culture. The remaining domains, including
the rest of `ui/src/lib/`, move in recursive waves.

**Rule.** A file does one job, a module hides its internals behind a narrow
facade, and callers depend on the facade — never on another module's private
files or shared mutable state.

## What a module owns

Each module is a **black box** with an explicit contract:

- **One responsibility** — state it in one sentence without “and”.
- **Public facade** — Rust `mod.rs`/crate re-exports; UI `index.ts`/typed
  exports. Callers keep working through compatibility re-exports while a
  domain moves.
- **Inputs and outputs** — typed arguments, results, events, routes, selectors
  and serialized shapes. `docs/contract/rust-api.md` solids remain unchanged.
- **Errors and invariants** — invalid input, cancellation, persistence and
  concurrency rules are part of the contract, not hidden in one caller.
- **Side effects and owned state** — filesystem, network, DB rows, in-memory
  clocks and DOM events have one clear owner.
- **Tests and fixtures** — unit tests sit beside pure logic; route/UI behavior
  is exercised through the browser lane and `ui/scripts/test-lib.mjs`.

The module's public contract must be understandable without reading its private
submodules. Private helpers stay private.

## The dependency DAG

Modules form a directed acyclic graph: caller → callee. Reject cycles and break
them with an explicit event, queue, callback, adapter or narrow interface.
Domain modules may import shared primitives and lower-level modules; they must
not reach into a sibling module's private files. Generic buckets such as
`ui/src/lib/` or server `lib.rs` are for cross-cutting primitives, not new
domain logic.

## The invariant

A behavior-preserving refactor changes **file ownership**, never observable
behavior:

- exported names/signatures, routes, JSON, schema, storage and selectors are
  unchanged;
- tests move with their code and are not weakened to get green;
- compatibility facades re-export moved code until every caller migrates, then
  the old path is deleted;
- each recursive-improvement wave reduces modularity debt and preserves all
  behavior gates.

A diff that mixes a refactor with a behavior change has broken the invariant;
split it into a separate feature decision or record the drift first.

## How to modularize one slice (recipe)

1. **Anchor** in the isolated worktree and goal ledger; read the contract and
   `docs/concepts/modularity.md`.
2. **Inventory** the target files, line counts, imports, side effects and tests.
3. **Plan** the module card, dependency DAG, disjoint file set, facade and
   migration shim using `.agents/skills/blackbox-module-planning/SKILL.md`.
4. **Extract** one cohesive responsibility into submodules and preserve the
   public facade using `.agents/skills/modular-blackbox-coding/SKILL.md`.
   Keep new source files under the 450-line hard cap (target 300–350) and
   update the modularity debt manifest only for debt this slice removes.
5. **Verify** smallest tests first, then full gates:
   `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1`,
   `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`,
   `node --test ui/scripts/test-lib.mjs`, `bash scripts/check-culture.sh`,
   `bash scripts/check-modularity.sh`.
6. **Browser lane** for UI, routes, watcher/assistant/server-runtime changes:
   follow `.agents/skills/fnscope-browser-test/SKILL.md`. Lock HKCs, start a
   fresh temp DB + loopback mock, assert DOM + API + network + clean console,
   fix and rerun before stacking.
7. **Critics** — `.agents/skills/recursive-improvement/SKILL.md` requires
   2–3 independent read-only critic agents per wave with live runtime probes.
   When the user directs subagents to inherit the current model, every critic
   uses that model explicitly. Fix P0/fixable P1 findings before commit.
8. **Stack** one verified slice per commit/PR; stop at the human merge gate.

## Enforcement gate

`scripts/check-modularity.sh` runs in the CI `Verify` job (`.github/workflows/ci.yml`)
and locally. It enforces:

- **Hard line cap:** Rust/TS/TSX/JSX/JS files under `crates/`, `ui/src/` and
  `apps/desktop/src-tauri/src/` over 450 lines fail unless named in
  `scripts/modularity-debt.txt` with their current ceiling. Test helpers under
  `ui/scripts/` and generated `ui/dist` are outside this source scan.
- **Ratchet:** the debt manifest may only shrink; a reduction below the
  recorded ceiling fails until the manifest is tightened, and a `size` entry
  for a file now under the cap must be removed (`boundary` entries are for
  with-cap misplaced `ui/src/lib` files). The gate compares against the git
  base ref (`main` by default, `MODULARITY_BASE_REF` override): new debt paths
  and raised ceilings fail, including the initial bootstrap wave where debt is
  allowed only for files already at least that large in base. CI uses
  `github.event.before` on pushes to main and `main` on PRs; plain non-git
  export directories still get the hard cap and boundary rules but skip the
  base-ref ratchet check. The self-test covers oversize files, stale ceilings,
  unlisted `ui/src/lib` domain files, boundary/size kind rules, CRLF manifests,
  `.jsx`/desktop scans and the git ratchet (bootstrap existing debt, new-file
  debt rejection, raised-ceiling rejection).
- **Boundary rule:** new files directly in `ui/src/lib/` must be listed in the
  tiny cross-cutting allowlist; domain code belongs under its domain module
  (`ui/src/<domain>/`), never added to the generic bucket.
- **Fresh-file rule:** files created/changed outside the baseline may not grow
  across the hard cap; test fixtures and generated `ui/dist` are excluded.
- **Self-test:** `--self-test` proves the gate rejects oversize files, stale
  ceilings, unowned `ui/src/lib/` files and passes a clean fixture.

The debt manifest is a shrinking ledger, not a waiver. The modularization goal
closes only when `scripts/modularity-debt.txt` is empty and the gate is green.

## Anti-patterns

- **God files:** `lib.rs`, `App.tsx`, `api.ts` or an oversized domain file
  absorbing a new feature because it is already open.
- **Dumping-ground helpers:** adding a domain helper to `ui/src/lib/` or a
  server `lib.rs` instead of its domain module.
- **Leaky re-exports:** callers importing `watchers/verdict` internals instead
  of the watcher facade, or a compat shim kept forever.
- **Cycle by convenience:** sibling modules importing each other's internals
  instead of an adapter/event seam.
- **Behavior smuggling:** renaming, route changes, schema changes or selector
  changes hidden inside a “refactor”.
- **Test weakening:** deleting/rewriting assertions to make a move green.

## Current contract status (the locked seam)

- Server session runtime: `crates/fnscope-server/src/session/`.
- Server watcher domain: `crates/fnscope-server/src/watchers/` with the same
  `watchers::*` API.
- UI watcher domain: `ui/src/watchers/` with `rules`, `tools`, `verdict`,
  `presentation`, `draft`, workspace hook/components, stickers and `index.ts`.
  Watcher types are re-exported from `ui/src/lib/types.ts` during migration.
- Repo-local skills live under `.agents/skills/`; the browser lane is part of
  the recursive-improvement wave gate.
- `docs/contract/rust-api.md` remains the locked schema contract; modularity
  changes ownership, never behavior.
