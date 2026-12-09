# IMPL — schema-scanning (Feature: code-level schema extraction)

Status: Complete (2026-12-09)
Date: 2026-12-09
Pack: schema-scanning
GRILL: `GRILL-schema-scanning.txt`
PRD-TRD: `PRD-TRD-schema-scanning.md`
VERIFY: `VERIFY-schema-scanning.md`

## Delivery lanes

| Lane | Owner | Owned files | Depends on |
|---|---|---|---|
| B | backend worker (DeepSeek Flash) | `crates/fnscope-parser/**`, `crates/fnscope-model/**`, `crates/fnscope-core/**`, `crates/fnscope-store/**`, `crates/fnscope-server/**`, `crates/fnscope-cli/**`, `tests/fixtures/schema_app/**` | contract §22 |
| U | UI worker (DeepSeek Flash) | `ui/src/api.ts`, `ui/src/App.tsx`, `ui/src/views/{props,NodeView,MapView,SplitView}.tsx`, related new view components, `ui/scripts/test-lib.mjs` | contract §22 |
| O | orchestrator | contract, pack docs, sim, gates, browser, PR | — |

Backend and UI are disjoint and run in parallel.

## Phases

### Phase 1 — Model and origin
- [ ] `SchemaRecord.origin` (default `authored`) + `source_file`; `FunctionSchemaLink`;
  `ScannedMerge`.
- [ ] Serde defaults keep old payloads valid; schema validate unchanged.
- [ ] Tests: old JSON reads as authored; round-trip.

### Phase 2 — Parsers
- [ ] TS interfaces/type aliases/classes (exported, ≥2 fields).
- [ ] Python Pydantic/SQLAlchemy/dataclass classes.
- [ ] Go exported structs; Rust pub structs with public fields.
- [ ] Prisma models + relations; SQL CREATE TABLE + FKs.
- [ ] Relation hints resolved by name after collection.
- [ ] Tests per format + noise filter.

### Phase 3 — Scan wiring
- [ ] `ScanReport.schemas` + `schema_links`; graph untouched.
- [ ] Touchpoints from parameters/returns/module/body with kind precedence.
- [ ] Core tests incl. `FnGraph` shape stable.

### Phase 4 — Store merge
- [ ] Schema 7 additive columns + `function_schema_links`.
- [ ] `upsert_scanned_schemas` with authored protection, id/constraint/relation-id
  preservation, scanned updates, generated ids for new, link replacement, `forget`.
- [ ] Tests: authored untouched, rescan idempotent, removed fields dropped on scanned,
  relation ids preserved, links replaced.

### Phase 5 — Surfaces
- [ ] Scan callers persist artifacts (CLI `scan`, `open`, `generate`).
- [ ] `GET /schema-links`; CLI `schema links`; MCP `list_schema_links`; forwarding/local.
- [ ] Route/CLI/MCP tests; old schema JSON still accepted.

### Phase 6 — UI
- [ ] Fetch links with the schema poll; store in App; pass `schemaLinks`.
- [ ] Node function/schema badges, One Hop chips, Split schema panel chips.
- [ ] Helper tests for link grouping/kinds.

### Phase 7 — Evidence
- [ ] Multi-language fixture + `simulate.sh`.
- [ ] Browser: scan the fixture, see schemas + READS/WRITES badges, authored protection.
- [ ] Docs/drift/ledger, full gate, PR.

## Risks

- Over-matching links by name; word boundaries + ≥3 chars.
- Authored protection must be enforced in one transaction.
- Scanner noise; the exported/≥2-field filter is the guard.
