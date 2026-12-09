# Goal — Unified inspection views + code-level schema scanning

Status: Active (2026-12-09)
Source spec: `C:\Users\shuga\Desktop\shared\fnscope\unified_inspection_views_schema_scanning.md`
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
