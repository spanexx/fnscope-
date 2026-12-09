# PRD-TRD — schema-scanning (code-level schema extraction & links)

Status: Locked
Date: 2026-12-09
Pack: schema-scanning
GRILL: `GRILL-schema-scanning.txt`
Contract: `docs/contract/rust-api.md` §22

## Product intent

Opening an existing backend project should populate the Data Model canvas with the project's
real tables, structs and models — and connect controllers to the data they touch — without
ever overwriting schemas the developer authored.

## Behavioral spec

1. **TypeScript** — an exported `interface User { id: string; email: string }` becomes a
   schema `User` with two fields, `origin: scanned`, `sourceFile` set.
2. **Prisma** — `model Wallet { id String @id; balance Int; owner User @relation(...) }`
   becomes `Wallet` with fields and a relation to `User` by model name.
3. **SQL** — `CREATE TABLE orders (...)` plus `FOREIGN KEY (user_id) REFERENCES users(id)`
   becomes `orders` with fields and a relation to `users`.
4. **Python** — a Pydantic/SQLAlchemy/dataclass class becomes a schema with annotated
   fields; unannotated or one-field classes are ignored.
5. **Go / Rust** — exported Go structs and `pub` Rust structs become schemas; field types
   keep their source text.
6. **Noise** — non-exported types, helper types with fewer than two fields, and files outside
   the model-ish paths are skipped (except `schema.prisma`/`*.sql`).
7. **Authored protection** — an authored schema with a custom constraint pill and a stable id
   is byte-identical after a rescan; the merge reports it as protected.
8. **Scanned update** — a rescanned schema keeps its id and matching field ids/constraints,
   takes new types, gains new fields, and drops fields removed from the code.
9. **Layout** — a schema's saved `(x, y)`/size in UI state is untouched by a scan.
10. **Links** — a function whose parameter/return/body mentions a schema gets a link; the
    kind follows the strongest verb (deletes > creates > writes > reads), deduped per pair.
11. **Graph stability** — `FnGraph` JSON and `schemaVersion` are unchanged; `ScanReport`
    carries `schemas` and `schemaLinks`.
12. **Parity** — HTTP `GET /schema-links`, CLI `schema links`, MCP `list_schema_links` return
    the same links; schemas expose `origin`/`sourceFile`.
13. **UI** — One Hop and Split show READS/WRITES chips for linked functions/schemas; scanned
    schemas appear on Node without manual entry.
14. **Empty/noise** — a repo with only helper types returns zero schemas and zero links.
15. **Synced** — a candidate from a `fnscope:generated` file has `origin: synced`.

## Technical design

### Parser (`fnscope-parser`)

- New schema extraction entry per supported language, reusing the existing tree-sitter
  parsers: `typescript`, `python`, `go`, `rust`. Prisma and SQL use small text scanners
  (they have no tree-sitter grammar in the crate).
- Shared `SchemaCandidate` shape: name, source relative path, fields (name/type/required/
  constraints), relation hints (target name, kind, label).
- Export/public + ≥2 fields filter; relation hints resolved after all candidates are known.

### Core (`fnscope-core`)

- `ScanReport` gains `schemas: Vec<SchemaRecord>` and `schema_links: Vec<FunctionSchemaLink>`.
- `scan_with_registry` collects candidates per file, resolves relations, and derives
  touchpoints from the built `FnRecord`s.
- `FnGraph` construction is untouched.

### Store (`fnscope-store`)

- Schema 7: `schemas.origin`, `schemas.source_file`, `function_schema_links`.
- `upsert_scanned_schemas` with the match/merge rules in §22 and a `ScannedMerge` report.
- `schema_links` read; `forget` cleans links.

### Server / CLI / MCP

- Schema list already serializes the record; add the two fields and the links route.
- Scan callers (`open`, `generate`, CLI `scan`, `scan_into_store`) persist report schemas and
  links after `upsert_graph`.
- `fnscope schema links`; MCP `list_schema_links`.

### UI

- Fetch links alongside schemas (same poll), store in App, pass `schemaLinks`.
- One Hop: function mode lists touched schemas with kind chips; schema mode lists linked
  functions with kinds. Split: schema panel lists linked functions with kinds. Node: a small
  badge on function/schema cards when links exist.
- Reuse the existing `schemaLinks?: Array<{fnId; schemaId; kind}>` prop added for D-27.

## Simulation contract

`simulate.sh` seeds a multi-language fixture (Prisma + SQL + TS + Python + Go + Rust) with
functions referencing the models, runs `fnscope scan`, and asserts: schema count, origins,
source files, at least one relation, links with expected kinds, `FnGraph` still 1.0.0, and
authored protection (create an authored schema + custom constraint, rescan, assert identical).
Then HTTP links, CLI links, MCP links, and the UI bundle markers.

## Out of scope

Destructive schema deletion, ORM runtime semantics, migrations, and codegen changes.
