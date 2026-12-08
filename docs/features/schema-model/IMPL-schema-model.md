# IMPL: Schema Model & Storage

**Slug:** schema-model
**Status:** Complete
**Date:** 2026-12-08

## Phase Plan

Serial lane: every phase touches the same additive contract and the server depends on
the store, so one writer keeps the crates consistent. No new external dependency is
required; `serde_json` and `rusqlite` already ship.

### Phase 1: Contract, status and origin docs — Complete 2026-12-08

**Build:**
- `docs/contract/rust-api.md` §18: additive types, store operations, routes, CLI and
  MCP tools from PRD-TRD "Technical Design".
- `docs/STATUS.md` current-focus line; confirm no drift entry is open for this area.
- Keep `FnGraph` and `schemaVersion: "1.0.0"` untouched (PRD-TRD Non-Goals).

**Verify:**
- [ ] `bash scripts/check-culture.sh` → `CULTURE_OK`
- [ ] contract names match the PRD-TRD exactly (`SchemaRecord`, `SchemaField`,
  `SchemaRelation`, `CreateSchemaOutcome`, `DeleteSchemaOutcome`)

**Blocked by:** nothing.

### Phase 2: Model — Complete 2026-12-08

**Build:**
- `crates/fnscope-model/src/lib.rs`: `SchemaRecord`, `SchemaField`,
  `SchemaRelation`, `normalized()`, `ensure_ids()`, `validate()` (GRILL validation
  rules; freeform types, kinds and constraint keys).
- `#[cfg(test)]` tests for serde camelCase, id generation/charset, blank names,
  case-insensitive duplicate field names, duplicate child ids and self-relations.

**Verify:**
- [ ] `cargo test -p fnscope-model`
- [ ] a JSON round-trip proves `fieldType` and `targetSchemaId` keep their names

**Blocked by:** Phase 1.

### Phase 3: Store — Complete 2026-12-08

**Build:**
- `crates/fnscope-store/src/lib.rs`: `STORE_SCHEMA_VERSION = 5`; three tables with
  `ON DELETE CASCADE`; `create_schema`, `upsert_schema`, `list_schemas`, `get_schema`,
  `delete_schema`; relation-target check inside the write transaction; delete-blocking
  with `SchemaReferrer`; explicit `forget` cleanup.
- `#[cfg(test)]` tests: CRUD and order, duplicate create, update removes children,
  unknown relation target, blocked delete, self-relation delete, v4 -> v5 migration,
  forget cleanup, schema survival across `upsert_graph`.

**Verify:**
- [ ] `cargo test -p fnscope-store`
- [ ] migration test starts from a v4 database and keeps a blueprint row

**Blocked by:** Phase 2.

### Phase 4: Server routes — Complete 2026-12-08

**Build:**
- `crates/fnscope-server/src/lib.rs`: four routes under
  `/api/scopes/{id}/schemas`; scope resolution reused from `scoped_blueprint`;
  `spawn_blocking` for every store call; 400/404/409/503 mapping; registry refresh
  after writes; body/path id mismatch check.
- `#[cfg(test)]` router tests: list/create/update/delete, duplicate 409, unknown 404,
  referenced 409 with `referrers`, validation 400, manifest-only scope 404, and
  `GET /api/scopes` unchanged.

**Verify:**
- [ ] `cargo test -p fnscope-server`
- [ ] existing blueprint, invoke and scope tests still pass

**Blocked by:** Phase 3.

### Phase 5: CLI and MCP — Complete 2026-12-08

**Build:**
- `crates/fnscope-cli/src/cli.rs`: `Schema` group with `list`, `create`, `get`,
  `update`, `delete` and `--db`/`--json`; parse tests.
- `crates/fnscope-cli/src/main.rs`: payload reading (`inline`, `@file`, `-`), path
  canonicalization, scope-id derivation, active-server forwarding, local fallback.
- `crates/fnscope-cli/src/active_server.rs`: scoped GET/POST/PUT/DELETE helpers with
  status-aware errors (`RouteUnavailable` for 404/405).
- `crates/fnscope-cli/src/mcp.rs`: four tools in `tools/list` and `call_tool`, with
  `scopeId`/`path` addressing and local/remote parity.
- Tests: CLI list/create/get/update/delete, validation failure, MCP tools/list and
  each tool call, unknown tool, bad arguments.

**Verify:**
- [ ] `cargo test -p fnscope-cli`
- [ ] MCP tests run through `handle_line` and prove `isError:true` on a bad body

**Blocked by:** Phase 4.

### Phase 6: Integration, simulation, drift and gate — Complete 2026-12-08

**Build:**
- `docs/features/schema-model/simulate.sh`: the post-impl script from the PRD-TRD
  Simulation Contract (CLI -> HTTP -> MCP -> re-scan -> forget).
- `docs/features/schema-model/VERIFY-schema-model.md`: evidence per scenario.
- Reconcile `simulate-pre.sh` into the canonical `simulate.sh`, archive or remove the
  pre-impl script, update `README.md` CLI usage and `.reports/goal-build-fnscope.md`.
- Drift check sub-agent; log any gap before changing code.

**Verify:**
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --workspace`
- [ ] `npm --prefix ui test`
- [ ] `node ui/scripts/check-ui.mjs`
- [ ] `bash scripts/check-culture.sh`
- [ ] `bash docs/features/schema-model/simulate.sh` → `SCHEMA_SIM_OK`

**Blocked by:** Phase 5.

## Phase Dependencies

`1 -> 2 -> 3 -> 4 -> 5 -> 6`. Phase 5 cannot start before the routes exist because
the CLI forwards to them; a local-only first cut would duplicate status-code logic and
then be rewritten.

## Test Strategy

Unit tests live beside each module in `#[cfg(test)]`. Model tests are pure serde and
validation. Store tests use the existing `TestDir` helper and a temporary database.
Server tests build the router with a stored workspace and call it without a socket.
CLI tests call `run_schema_*` or the parsed commands directly; MCP tests call
`handle_line` with one JSON line. The post-impl simulation is the only test that
touches a real process, port and database end to end.

## Dependency Analysis (opensrc)

No new external dependency. `rusqlite`, `serde`, `serde_json`, `chrono` and `ureq`
are already in the workspace; the id generator uses `std` only.

## Rollout

Additive store migration on open: a v4 database gains three tables and records version
5. No backfill and no rewrite. Old binaries ignore the new tables; a downgrade is not
supported but loses no function graph. The workspace version stays `0.12.0`; no tag,
installer or release is cut.

## Risk Notes

- **Path identity:** the CLI resolves `--path` with `fnscope_store::canonical_root`
  and derives the scope id with `scope_id_for_root`; do not compare raw display names.
- **URL ids:** schema ids travel in a path segment; the model must reject `/`, `?`,
  `#`, `%` and whitespace before any route sees them.
- **Update semantics:** PUT is a full replacement. Tests must prove a removed child
  row is gone and a kept id survives.
- **Delete ordering:** a self-relation must not block deleting its own schema, but a
  relation from another schema must.
- **Older server:** a route 404 must not be confused with an unknown schema; fall
  back only when the route itself is absent, and surface 400/404/409 from a live
  server.
- **Windows/Linux:** every test uses temp paths and no hardcoded drive or home path.
