# IMPL — blueprint-gap-checker (Feature 5)

Status: Complete (2026-12-09)
Date: 2026-12-09
Pack: blueprint-gap-checker
GRILL: `GRILL-blueprint-gap-checker.txt`
PRD-TRD: `PRD-TRD-blueprint-gap-checker.md`
VERIFY: `VERIFY-blueprint-gap-checker.md`

## Delivery lanes

| Lane | Owner | Result |
|---|---|---|
| B5 | backend worker (DeepSeek Flash) | `01519a8`; snapshot types, store snapshot, nine rules, route, CLI + MCP; 27 new Rust tests |
| U5 | UI worker (DeepSeek Flash) | `1ded585`; helpers, API, assistant panel, Apply Fix, badges; 6 new UI tests |
| O | orchestrator | contract, docs, sim, import-cycle refactor, null-function assistant, human CLI line, gates, browser, PR |

## Phases

### Phase 1 — Snapshot + types — Complete
`BlueprintSnapshot`, `BlueprintFinding`, `BlueprintPatch`, `BlueprintCheck` and
`BlueprintCheckCounts` in `fnscope-model`; `Store::blueprint_snapshot`; tests.

### Phase 2 — Rules — Complete
`fnscope_core::check_blueprint` with the nine rules, deterministic ids and ordering; patch
bodies are complete PUT payloads; nine rule tests plus determinism/empty tests.

### Phase 3 — HTTP — Complete
`POST /api/scopes/{id}/blueprint/check` via `spawn_blocking`, 200/404/503, no writes.

### Phase 4 — CLI + MCP — Complete
`fnscope check --path [--json]` with forwarding and local fallback; human lines are
`severity rule kind:id message` (contract §20 wording matched in the orchestrator pass).
MCP `check_blueprint`.

### Phase 5 — UI — Complete
`lib/blueprintCheck.ts` (normalize, rank/sort, owner lookup, merge, empty), API check call,
Assistant **Inspect Blueprint**, severity chips, Apply Fix, card badges. The import cycle was
removed by moving patch application to `api.ts`; the assistant dock now accepts a null
function so the audit works on data-only projects (D-25).

### Phase 6 — Evidence — Complete
Canonical sim; browser checklist; README/STATUS; ledger; full gate.

## Gate evidence

- `cargo fmt --all -- --check` clean
- `cargo test --workspace`: 460 passed
- `npm --prefix ui test`: 52 passed
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (102 source files)`
- `bash scripts/check-culture.sh`: `CULTURE_OK`
- `bash docs/features/blueprint-gap-checker/simulate.sh`: `BLUEPRINT_CHECK_SIM_OK`

## Deviations

- The v1 checker is deterministic rather than a model call; the snapshot is AI-ready and the
  contract is unchanged (GRILL, D-25 note).
- The assistant dock changed from function-only to scope-level so a data-only blueprint can be
  audited (D-25).
