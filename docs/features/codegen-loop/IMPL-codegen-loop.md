# IMPL — codegen-loop (Feature 6)

Status: Complete (2026-12-09)
Date: 2026-12-09
Pack: codegen-loop
GRILL: `GRILL-codegen-loop.txt`
PRD-TRD: `PRD-TRD-codegen-loop.md`
VERIFY: `VERIFY-codegen-loop.md`

## Delivery lanes

| Lane | Owner | Result |
|---|---|---|
| B6 | backend worker (DeepSeek Flash) | `b5417e7`; model/core/server/CLI/MCP, containment + templates + route tests |
| U6 | UI worker (DeepSeek Flash) | `917b701`; plan dialog, API, header action, GENERATED chips; 5 new UI tests |
| O | orchestrator | contract, docs, sim, empty-plan fix, overwrite re-plan, MCP assertion, gates, browser, PR |

## Phases

### Phase 1 — Types and containment — Complete
`GenerateOptions`, `GeneratedFile`, `GeneratedLink`, `GeneratePlan`; `safe_join` with
deepest-ancestor canonicalization and slug-only paths; escape tests.

### Phase 2 — Planner and templates — Complete
TS/Prisma, Python, Rust, Go and fallback schema and draft templates with markers,
`fnscope:fn=` and step comments; created/updated/unchanged/blocked; capped diffs; links.
The orchestrator made an empty blueprint produce zero files (no stray schema file) and
updated the core test.

### Phase 3 — Atomic apply — Complete
Temp file + rename inside the target directory; blocked and unchanged skipped; idempotent
second apply; overwrite restores the marker.

### Phase 4 — HTTP — Complete
`POST /api/scopes/{id}/generate` with `dryRun`/`overwrite`; apply then `scan` +
`upsert_graph` + registry refresh; 400/404/409/503; route tests.

### Phase 5 — CLI + MCP — Complete
`fnscope generate --path [--dry-run] [--overwrite] [--json]` with forwarding/local fallback;
MCP `generate_code`. The MCP test now asserts a draft-only plan creates at least one file.

### Phase 6 — UI — Complete
`lib/codegen.ts`, `generateCode`, `GenerateDialog` (summary, per-file diffs, blocked warning,
overwrite consent that re-plans), header action, `GENERATED` chip. The orchestrator added
the overwrite checkbox and its re-plan.

### Phase 7 — Evidence — Complete
Sim, browser checklist, README/STATUS, ledger, full gate.

## Gate evidence

- `cargo fmt --all -- --check` clean
- `cargo test --workspace`: 474 passed
- `npm --prefix ui test`: 57 passed
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (104 source files)`
- `bash scripts/check-culture.sh`: `CULTURE_OK`
- `bash docs/features/codegen-loop/simulate.sh`: `CODEGEN_SIM_OK`

## Deviations

- Python/Rust/Go function bodies are minimal stubs (`raise`/`todo!`/`panic!`) so the files
  parse; the inputs, steps, returns and errors are expressed in comments and signatures.
  No package manager runs.
- The apply result links drafts by file+symbol; the draft is not deleted or converted, it
  gains a `GENERATED` chip and the scanned FN block appears beside it.
