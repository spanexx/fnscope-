# IMPL — draft-functions (Feature 4)

Status: Complete (2026-12-09)
Date: 2026-12-09
Pack: draft-functions
GRILL: `GRILL-draft-functions.txt`
PRD-TRD: `PRD-TRD-draft-functions.md`
VERIFY: `VERIFY-draft-functions.md`

## Delivery lanes

The crate chain is linear (model → store → server → CLI/MCP), so the backend is one lane.
The UI helper lane is independent and runs in parallel; the UI canvas lane starts after
both land. The orchestrator owns the contract, drift, status, pack docs, full gate,
commit and PR.

| Lane | Owner | Owned files | Result |
|---|---|---|---|
| B | backend worker (DeepSeek Flash) | model, store, server, CLI/MCP | `286888e`; 18 new tests |
| U | UI helper worker (DeepSeek Flash) | types, drafts helpers, api, uiState, tests | `c0d4755`; 8 new tests |
| C | UI canvas worker (DeepSeek Flash) | DraftLayer/Card/Wires/Hover/Dialog, Inspector, NodeView, App | `3d5be81` |
| O | orchestrator | contract, pack docs, README/STATUS, drift, sim, gates | this run |

## Phases

### Phase 1 — Model — Complete
`DraftFnRecord`/`DraftFnInput`/`DraftFnStep`/`FnSchemaEdge` with camelCase serde;
`normalized`, `ensure_ids` (`dfn_/inp_/stp_/fse_`), `validate`; five tests.

### Phase 2 — Store — Complete
Store schema 6 with four additive tables; CRUD and atomic child replacement;
`DeleteSchemaOutcome::Referenced { schemas, drafts }`; `forget` cleanup; six tests
including schema-5 migration, id preservation, blocked delete with edge ids, re-scan
survival and forget.

### Phase 3 — Server — Complete
Four scoped routes with `spawn_blocking` and registry refresh; `{"draft":…}` on
create/update, `{"drafts":[…]}` on list; `draftReferrers` on the schema-delete `409`;
three route tests.

### Phase 4 — CLI + MCP — Complete
`fnscope draft list|create|get|update|delete` with `@file`/stdin bodies, active-server
forwarding and local fallback; four MCP tools; four tests.

### Phase 5 — UI helpers — Complete
Types, `lib/drafts.ts` (normalization, payloads, edge checks, layout, module groups),
API client, `draftPositions`/`draftSizes` normalizers, eight tests.

### Phase 6 — UI canvas + editor — Complete
Draft layer with module containers, cards, resize/minimize, hover, wire drag and edge
dialog; Draft Inspector; App poll/selection/positions/sizes; Fit includes the draft band.
The orchestrator added the draft-referrer 409 lines (D-24) and pluralised the header.

### Phase 7 — Evidence and gate — Complete
Canonical `simulate.sh`; browser checklist; README/STATUS; drift D-22…D-24; full gate.

## Gate evidence

- `cargo fmt --all -- --check` clean
- `cargo test --workspace`: 440 passed
- `npm --prefix ui test`: 47 passed
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (101 source files)`
- `bash scripts/check-culture.sh`: `CULTURE_OK`
- `bash docs/features/draft-functions/simulate.sh`: `DRAFT_FUNCTIONS_SIM_OK`

## Deviations

- Edges are embedded in the draft payload instead of separate wiring routes (D-22).
- The pre-impl simulation was skipped under the operator's autonomous-delivery request
  (D-23); the canonical simulation and browser evidence carry the proof.
- The inspector's first 409 rendering omitted draft referrers; fixed and tested (D-24).
