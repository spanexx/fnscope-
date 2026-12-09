# Goal — Unified inspection views + code-level schema scanning

Status: Active (2026-12-09)
Source spec: `../unified_inspection_views_schema_scanning.md` (operator-supplied, outside the repo)
Base: `main` @ `58ca504` (Features 4–7 merged via #8)
Stack: `feat/unified-selection-views` → `feat/schema-scanning` (native `gh stack`)

## Outcome

1. **Unified selection (surgical).** Raw, Split, One Hop and Story work with a Function
   selected, a Schema selected, or nothing selected (scope mode). Selection survives view
   switches; each view has an inline Function/Schema switcher; Raw has a
   `Selected | Full Project` toggle; no dead ends or errors with 0 functions.
2. **Code-level schema scanning (feature).** The scanner extracts neutral schema
   candidates from Prisma, SQL DDL, TypeScript, Python, Go and Rust; merges them
   non-destructively with `origin` metadata (`authored | scanned | synced`); preserves
   authored schemas, ids, constraints and positions; extracts function→schema touchpoints
   (`reads | writes | creates | deletes`) and exposes them over HTTP/CLI/MCP so One Hop
   and Split can show them.

## Evidence

- Item 1: UI helper tests for selection resolution in all three states; browser walk of
  every tab from a schema selection, a function selection and scope mode; zero console
  errors; `npm --prefix ui test`, `check-ui`, `cargo test --workspace` (unchanged Rust).
- Item 2: parser tests per format; store tests proving authored schemas/ids/constraints/
  positions survive rescans; route/CLI/MCP tests; `simulate.sh`; browser: scan a fixture
  repo, see schemas and READS/WRITES links; full gate incl. `cargo fmt`, 3-surface parity.
- Each item: `CULTURE_OK`, full workspace tests, UI tests, check-ui, its sim where
  applicable.

## Scope

In: `ui/src` view/selection layer; `crates/fnscope-parser`, `fnscope-core` scan,
`fnscope-store`, `fnscope-server`, `fnscope-cli`; contract §22; feature docs; drift;
ledger; fixtures; UI links/tests.

Out: code generation changes, new runners, package installs, rewriting the existing
schema model, breaking `FnGraph` `schemaVersion: "1.0.0"` or Feature 2's wire format.

## Authority (delegated)

Decide and document everything reversible and inside scope: naming, file split, merge
strategy for scanned schemas, origin transition rules, touchpoint vocabulary, view
layouts, model choice, test shape, sim shape. Record each decision with its why in the
GRILL/PRD, drift D-N, or this ledger.

Stop and surface only for: a locked contract/schema break, scope expansion, destructive
migration, security/ethics conflict, or the human merge gate. Never merge/publish.

## Budget

Two items; at most two implementation waves each; three attempts per failure class; if a
gate stays red after a real strategy change, stop and report the exact command/output.

## Route

1. Item 1 → **surgical-change**: D-27 (views assume a function; schema selection is a dead
   end), smallest UI change, update `docs/features/workspace-ui/` evidence.
2. Item 2 → **feature-pipeline**: new pack `docs/features/schema-scanning/` with
   GRILL/PRD-TRD/IMPL, contract §22, store schema 7 (additive), parser/store/server/CLI/MCP
   implementation, UI links, sim.

## Models

Implementation: `opencode-go/deepseek-v4.1-flash#high`. Scout/review: SubQ free
(`opencode-go/subq-savant-1.4-free#max`). No DeepSeek Pro, Luna, Gemini or paid fallbacks
unless a gate forces an explicit, documented exception.

## Ledger

`attempt → why it failed → what changed → next` is appended below as the run proceeds.

## Item 1 — Unified selection & schema-aware views

Attempt 1: delegated the whole UI change to one DeepSeek Flash worker in `usv-ui`, with the
D-27 contract and the four view behaviours. Result: 64/64 UI tests, `UI_CHECK_OK (109)`, build
green; browser walk passed.

Decisions taken (recorded in the PRD addendum and D-27):
- Selection is one primary `fn | schema | draft | null`; selecting one kind clears the other
  primary selections, while Node's schema/draft multi-select stays canvas-local.
- Function selection remains persisted (`selectedFnId`); schema/draft selection is in-memory so
  a restart cannot strand the app on a deleted block.
- A view receives `schemaLinks?: []` now; the scanner feature will populate it without changing
  the view contract again.
- Raw's Full Project payload is `{blueprint, schemas, drafts, functions}`.

Failure: the first `cargo build` in the fresh worktree failed in `tree-sitter-cpp` with
`ar: Cannot allocate memory` (parallel C builds on 3.7 GB). Retried with `CARGO_BUILD_JOBS=1`
and it passed (3m14s). Guardrail: fresh-worktree Rust builds run with a single job when the
machine is under 2.5 GB free.

Evidence: `docs/features/workspace-ui/VERIFY-workspace-ui.md` addendum; screenshots in
`.reports/unified-selection/`.

## Item 2 — Code-level schema scanning

Design decisions (recorded in the GRILL and contract §22):
- Scan artifacts ride on additive `ScanReport` fields; `FnGraph` stays at `1.0.0`.
- A standalone `extract_schemas` entry per format instead of a 16th `LanguageAdapter`
  method; `.prisma`/`.sql` are schema-only sources and never produce functions.
- Authored schemas are protected in the store merge; scanned/synced schemas keep schema
  id, field ids/constraints and relation ids by name.
- Origin `synced` is detected from the `fnscope:generated` file marker.
- Touchpoints are name-based with word boundaries and a deletes > creates > writes > reads
  precedence; links are derived data and replaced on each scan.
- The UI consumes the existing `schemaLinks` prop and renders kind chips in Node, Split and
  One Hop; no new authoring action.


### Item 2 result

Attempt 1: one backend worker (parser + core + store + surfaces) and one UI worker (link
chips) on disjoint files. The backend needed two test iterations to remap links to preserved
schema ids; it finished at `229ad8b` with all scoped crates green. The UI finished at
`a9788c0` with 71 tests.

Merged decisions (GRILL + contract §22): scan artifacts on `ScanReport`, `authored` protection
in the store transaction, `synced` from the generated marker, name-based touchpoints with
verb precedence, and the existing `schemaLinks` prop for UI chips.

Failures: a partial `node_modules` copy forced the UI worker to `npm install`; repaired by
copying the complete tree to the item worktree. Full workspace tests and builds use
`CARGO_BUILD_JOBS=1` on this 3.7 GB box.

Evidence: `docs/features/schema-scanning/VERIFY-schema-scanning.md`; screenshots in
`.reports/schema-scanning/`. Gate: 490 Rust tests, 71 UI tests, `UI_CHECK_OK (111)`,
`CULTURE_OK`, `SCHEMA_SCANNING_SIM_OK`.
