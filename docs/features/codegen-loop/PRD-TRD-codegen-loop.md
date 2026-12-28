# PRD-TRD — codegen-loop (Feature 6)

Status: Locked
Date: 2026-12-09
Pack: codegen-loop
GRILL: `GRILL-codegen-loop.txt`
Contract: `docs/contract/rust-api.md` §21

## Product intent

Close the loop: turn the verified blueprint into real source files inside the project, then
scan them automatically so the existing canvas, Invoke Drawer and runners can use them.

## Behavioral spec

1. **Plan** — `plan_generation` returns one `GeneratedFile` per schema file and per draft file
   with `created|updated|unchanged|blocked`, bytes and a capped diff; no disk write.
2. **Containment** — a target that resolves outside the canonical root (absolute, `..`, or a
   symlinked ancestor) is rejected before any write; the planner never emits such a path.
3. **Ownership** — generated files carry the marker; an unmarked existing target is `blocked`
   unless `overwrite` is true, and blocked targets are never written.
4. **Atomic apply** — an apply writes created/updated files through temp+rename, leaves
   unchanged files untouched, and reports `applied: true`.
5. **Stack mapping** — framework is saved metadata; language and database drive the paths in
   §21. TypeScript emits `prisma/schema.prisma` when the database text contains `prisma`
   case-insensitively (including the "PostgreSQL + Prisma" preset), otherwise Python, Rust, Go
   and the fallback produce their §21 paths; schemas feed the schema file, drafts the function
   files. No app scaffold, package manifest or bootstrap is generated.
6. **Stable continuity** — every draft file contains `fnscope:fn=<fnId>` and the plan returns a
   link with the deterministic symbol; the scanned `FnRecord` matches by file and symbol.
7. **Auto-scan** — an HTTP apply re-scans the project and refreshes the registry; a newly
   generated function is listed by `GET /api/scopes/{id}/fn-graph.json` afterwards.
8. **Dry run over HTTP** — `POST /api/scopes/{id}/generate {"dryRun":true}` writes nothing and
   leaves the graph unchanged.
9. **Status codes** — 400 malformed body, 404 unknown scope, 409 all blocked, 503 unavailable
   store.
10. **CLI** — `fnscope generate` prints the plan, `--dry-run` never writes, `--json` prints the
    HTTP shape, and a running server is used first.
11. **MCP** — `generate_code` returns the same JSON and honours `dryRun`/`overwrite`.
12. **UI** — **Generate Code** shows summary + per-file diffs + blocked warnings, states that
    output is framework-neutral with no app scaffold or package manifest, Confirm applies and
    refreshes, and linked drafts show `GENERATED`.
13. **No auto-install** — nothing runs `npm`, `pip`, `cargo` or `go`; the plan and CLI print a
    setup hint only.

## Technical design

- `fnscope-model`: `GenerateOptions`, `GeneratedFile`, `GeneratedLink`, `GeneratePlan`.
- `fnscope-core::codegen`: planner + atomic apply + `safe_join` containment; language
  templates for schemas and drafts; marker and `fnscope:fn=` comments.
- `fnscope-store`: reuse `blueprint_snapshot`; no new tables.
- `fnscope-server`: `POST /api/scopes/{id}/generate`, `spawn_blocking`, apply then
  `fnscope_core::scan` + `store.upsert_graph`, registry refresh.
- `fnscope-cli`: `generate` group with forwarding and local fallback; MCP `generate_code`.
- UI: `lib/codegen.ts` helpers, `generateCode` API, `GenerateDialog` in `views/codegen/`,
  a **Generate Code** button in the Node header, `GENERATED` chips from `links`.

## Simulation contract

`simulate.sh` seeds a TypeScript blueprint with one schema and one wired draft, runs a dry-run
plan (asserts `created`, marker, link), applies, asserts files exist with markers and the
function appears in the graph, runs a second apply (asserts `unchanged`), plants an unmarked
file to assert `blocked` then `--overwrite` (asserts `updated`), exercises the HTTP dry-run
and apply, the MCP tool, a `..`/absolute path rejection test, the empty blueprint, and the
embedded UI markers.

## Out of scope

Auto-installs, package manifests, editing generated code back into drafts, and new runners.
