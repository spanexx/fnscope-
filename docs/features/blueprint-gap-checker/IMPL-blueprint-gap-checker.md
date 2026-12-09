# IMPL — blueprint-gap-checker (Feature 5)

Status: In progress
Date: 2026-12-09
Pack: blueprint-gap-checker
GRILL: `GRILL-blueprint-gap-checker.txt`
PRD-TRD: `PRD-TRD-blueprint-gap-checker.md`

## Delivery lanes

| Lane | Owner | Owned files | Depends on |
|---|---|---|---|
| B5 | backend worker (DeepSeek Flash) | `crates/fnscope-model/**`, `crates/fnscope-core/**`, `crates/fnscope-store/**`, `crates/fnscope-server/**`, `crates/fnscope-cli/**` | contract §20 |
| U5 | UI worker (DeepSeek Flash) | `ui/src/lib/blueprintCheck.ts`, `ui/src/api.ts`, `ui/src/assistant/AssistantPanel.tsx`, `ui/src/App.tsx`, `ui/src/views/props.ts`, `ui/src/views/NodeView.tsx`, `ui/src/views/schema/SchemaLayer.tsx`, `ui/src/views/drafts/DraftCard.tsx`, `ui/scripts/test-lib.mjs` | contract §20 |
| O | orchestrator | contract, pack docs, README/STATUS, drift, sim, gate, PR | — |

The two lanes are disjoint (crates vs `ui/src`) and run in parallel.

## Phases

### Phase 1 — Snapshot + types
- [ ] `BlueprintSnapshot`, `BlueprintFinding`, `BlueprintPatch`, `BlueprintCheck`,
  `BlueprintCheckCounts` in `fnscope-model` with camelCase serde.
- [ ] `Store::blueprint_snapshot(root)` returns blueprint + schemas + drafts.
- [ ] Model/store tests: snapshot order and empty snapshot.

### Phase 2 — Rules
- [ ] `fnscope_core::check_blueprint(&BlueprintSnapshot) -> BlueprintCheck`.
- [ ] Nine rules from contract §20; deterministic ids and ordering.
- [ ] Tests: each rule fires and stays quiet, patches have complete PUT bodies,
  determinism, empty snapshot.

### Phase 3 — HTTP
- [ ] `POST /api/scopes/{id}/blueprint/check` via `spawn_blocking`.
- [ ] 404 unknown scope, 503 unavailable store, no writes.
- [ ] Route tests.

### Phase 4 — CLI + MCP
- [ ] `fnscope check --path [--json]` with forwarding and local fallback.
- [ ] `check_blueprint` MCP tool.
- [ ] CLI/MCP tests.

### Phase 5 — UI
- [ ] `ui/src/lib/blueprintCheck.ts`: types, `severityRank`, `findingTargetKey`,
  `mergeSeverities`.
- [ ] `fetchBlueprintCheck(scope)` in `api.ts`.
- [ ] Assistant panel: **Inspect Blueprint** button, findings list with severity chips,
  target ids and **Apply Fix** through `updateSchema`/`updateDraft`, then rerun.
- [ ] Card badges: a small severity marker on schema/draft cards whose id (or field id)
  appears in the findings.
- [ ] Helper tests.

### Phase 6 — Evidence
- [ ] `simulate.sh`: seed, CLI findings + patches, apply + re-check, HTTP, MCP, empty
  snapshot, UI markers.
- [ ] Browser check: Inspect, Apply Fix, badge, no console errors.
- [ ] Drift review, README/STATUS, ledger, full gate, PR.

## Dependencies

`1 -> 2 -> 3 -> 4` (backend) in one lane; `5` in parallel. The sim and browser check run
after both integrate.

## Risks

- The patch body must be a complete PUT payload; a partial body would erase fields.
- Findings must not mutate anything; only the UI Apply Fix writes.
- Badge mapping needs the field→schema owner lookup for field-level findings.
