# IMPL — draft-functions (Feature 4)

Status: In progress
Date: 2026-12-09
Pack: draft-functions
GRILL: `GRILL-draft-functions.txt`
PRD-TRD: `PRD-TRD-draft-functions.md`

## Delivery lanes

The crate chain is linear (model → store → server → CLI/MCP), so the backend is one lane.
The UI helper lane is independent and runs in parallel; the UI canvas lane starts after
both land. The orchestrator owns the contract, drift, status, pack docs, full gate,
commit and PR.

| Lane | Owner | Owned files | Depends on |
|---|---|---|---|
| B | backend worker | `crates/fnscope-model/**`, `crates/fnscope-store/**`, `crates/fnscope-server/**`, `crates/fnscope-cli/**` | contract §19 |
| U | UI helper worker | `ui/src/lib/types.ts`, `ui/src/lib/drafts.ts`, `ui/src/api.ts`, `ui/src/state/uiState.ts`, `ui/scripts/test-lib.mjs` | contract §19 |
| C | UI canvas worker | `ui/src/views/**`, `ui/src/drafts/**`, `ui/src/App.tsx`, `ui/src/schemas/**` | B + U integrated |
| O | orchestrator | `docs/contract/rust-api.md`, `docs/features/draft-functions/**`, `docs/drift.md`, `docs/STATUS.md`, README, `ui/dist`, `.reports/**` | — |

## Phases

### Phase 1 — Model
- [ ] `DraftFnRecord`/`DraftFnInput`/`DraftFnStep`/`FnSchemaEdge` with camelCase serde.
- [ ] `normalized`, `ensure_ids` (`dfn_/inp_/stp_/fse_`), `validate`.
- [ ] Tests: round-trip keys, generated-once ids, freeform kinds/labels, blank/duplicate
  rejection, unsafe ids.
- Gate: `cargo test -p fnscope-model`.

### Phase 2 — Store
- [ ] Bump `STORE_SCHEMA_VERSION` to 6; additive DDL.
- [ ] CRUD + atomic child replacement; sort order preserved.
- [ ] `delete_schema` returns `Referenced { schemas, drafts }`; `forget` cleanup.
- [ ] Tests: create/list/get order, duplicate, id preservation, edge target checks,
  blocked delete with `edgeIds`, drafts survive `upsert_graph`, schema-5 migration,
  forget.
- Gate: `cargo test -p fnscope-store`.

### Phase 3 — Server
- [ ] Four scoped routes with `spawn_blocking` + registry refresh.
- [ ] Status mapping and `draftReferrers` on the schema-delete `409`.
- [ ] Tests: CRUD route round-trip, 400/404/409, blocked delete body.
- Gate: `cargo test -p fnscope-server`.

### Phase 4 — CLI + MCP
- [ ] `DraftCommands` group with forwarding and local fallback; JSON body parsing.
- [ ] MCP tools and forwarding.
- [ ] Tests: parse, local CRUD, active-server forwarding, MCP round-trip.
- Gate: `cargo test -p fnscope-cli`.

### Phase 5 — UI helpers
- [ ] Types, API client, `uiState` maps/normalizers, `lib/drafts.ts` helpers.
- [ ] Tests for normalization, id-preserving payloads, edge rules, layout + module
  grouping, position/size normalizers.
- Gate: `npm --prefix ui test`.

### Phase 6 — UI canvas + editor
- [ ] Draft layer with module containers, cards, resize/minimize, select/open, hover.
- [ ] Edge wire + dialog to schema blocks; duplicate/missing target warnings.
- [ ] Draft Inspector drawer and App poll/wiring/save/delete.
- [ ] Fit includes drafts; external writes do not reset the transform.
- Gate: `npm --prefix ui test`, `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`.

### Phase 7 — Evidence and gate
- [ ] `simulate.sh` canonical sim; `SCHEMA`/`DRAFT` markers.
- [ ] Drift review, README/STATUS, ledger, browser evidence.
- [ ] `cargo fmt --all -- --check`, `cargo test --workspace`, UI tests, `check-ui`,
  `check-culture`, sim.
- [ ] Commit, push, PR against `fix/schema-constraint-rules`.

## Phase dependencies

`1 -> 2 -> 3 -> 4` (backend) and `5 -> 6` (UI). Backend and Phase 5 run in parallel;
Phase 6 starts after both are integrated. The final sim needs the built UI.

## Risks

- `DeleteSchemaOutcome::Referenced` changes shape; the server and store tests must move
  together.
- Draft blocks and schema blocks share the scene; gesture hit-testing must not let a
  draft consume a schema drag.
- Store schema-6 migration must preserve schema-5 data; the migration test is mandatory.
