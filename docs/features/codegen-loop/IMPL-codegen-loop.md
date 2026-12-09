# IMPL — codegen-loop (Feature 6)

Status: In progress
Date: 2026-12-09
Pack: codegen-loop
GRILL: `GRILL-codegen-loop.txt`
PRD-TRD: `PRD-TRD-codegen-loop.md`

## Delivery lanes

| Lane | Owner | Owned files | Depends on |
|---|---|---|---|
| B6 | backend worker (DeepSeek Flash) | `crates/fnscope-model/**`, `crates/fnscope-core/**`, `crates/fnscope-server/**`, `crates/fnscope-cli/**` | contract §21 |
| U6 | UI worker (DeepSeek Flash) | `ui/src/lib/codegen.ts`, `ui/src/api.ts`, `ui/src/views/codegen/**`, `ui/src/views/NodeView.tsx`, `ui/src/views/props.ts`, `ui/src/App.tsx`, `ui/src/views/drafts/DraftCard.tsx`, `ui/scripts/test-lib.mjs` | contract §21 |
| O | orchestrator | contract, docs, sim, gates, browser, PR | — |

The lanes are disjoint and run in parallel.

## Phases

### Phase 1 — Types and containment
- [ ] `GenerateOptions`, `GeneratedFile`, `GeneratedLink`, `GeneratePlan` in `fnscope-model`.
- [ ] `safe_join` + deepest-ancestor canonicalization in `fnscope-core::codegen`.
- [ ] Tests: absolute, `..`, symlink escape, slug-only paths.

### Phase 2 — Planner and templates
- [ ] Schema file per stack (TS/Prisma, Python, Rust, Go, fallback) with marker.
- [ ] One draft file per draft with inputs/steps/returns/errors and `fnscope:fn=` + step ids.
- [ ] `created/updated/unchanged/blocked` classification and capped diffs.
- [ ] Links with deterministic symbols.
- [ ] Tests: each stack, ownership/blocked/overwrite, unchanged, link ids.

### Phase 3 — Atomic apply
- [ ] temp+rename inside the same directory; blocked/unchanged skipped.
- [ ] Tests: file content, idempotent second apply, blocked not written, overwrite updates.

### Phase 4 — HTTP
- [ ] `POST /api/scopes/{id}/generate` with `dryRun`/`overwrite`; apply then scan +
  `upsert_graph` + registry refresh.
- [ ] 400/404/409/503 mapping; route tests including "dry run does not change the graph".

### Phase 5 — CLI + MCP
- [ ] `fnscope generate --path [--dry-run] [--overwrite] [--json]` forwarding/local.
- [ ] MCP `generate_code`.
- [ ] Tests.

### Phase 6 — UI
- [ ] `lib/codegen.ts` normalization + summary helpers; `generateCode` API.
- [ ] Generate Code dialog with summary, per-file action/path/bytes/diff, blocked warning,
  Confirm, apply + refresh.
- [ ] Node header button; `GENERATED` chip on linked drafts.
- [ ] Helper tests.

### Phase 7 — Evidence
- [ ] `simulate.sh`; browser check; drift review; README/STATUS/ledger; full gate; PR.

## Risks

- A planner bug must never write outside the root; containment tests gate the lane.
- Apply followed by scan must use the same canonical root the registry uses.
- Generated TypeScript must parse with the existing scanner; keep it plain (no decorators).
