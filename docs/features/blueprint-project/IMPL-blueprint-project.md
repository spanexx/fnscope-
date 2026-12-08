# IMPL: Project Blueprint & Stack Selection

**Slug:** blueprint-project
**Status:** Complete
**Date:** 2026-12-08

## Phase Plan

### Phase 1: Contract, drift and pack docs — ✅ Complete 2026-12-08
**Build:**
- `docs/contract/rust-api.md` section 17: `ProjectBlueprint`, store schema 4, routes,
  CLI, MCP and UI contract.
- `docs/drift.md` D-16 (empty scope list) with its closure note.
- GRILL, PRD-TRD and this IMPL.

**Verify:**
- [x] Every name in this IMPL appears in the contract.
- [x] `bash scripts/check-culture.sh` finds GRILL/PRD-TRD/IMPL (run in Phase 6).

**Blocked by:** nothing.

### Phase 2: Model and store foundation � ? Complete 2026-12-08
**Build:**
- `crates/fnscope-model/src/lib.rs`: `ProjectBlueprint` with camelCase serde and omitted
  options.
- `crates/fnscope-store/src/lib.rs`: `STORE_SCHEMA_VERSION = 4`, `blueprints` table,
  `create_project`, `blueprint`, and a `BlueprintError`/string error for blank fields.
- `ActiveServer {port,pid}` plus `active_server_path`, `read_active_server`,
  `write_active_server`, `remove_active_server` beside the store path.
- Keep `upsert_graph` blueprint-safe and cascade on `forget`.

**Verify:**
- [x] `blueprint_round_trips_and_survives_a_rescan`
- [x] `create_project_preserves_an_existing_scanned_graph`
- [x] `create_project_makes_a_missing_directory_and_an_empty_graph`
- [x] `schema_three_store_gains_the_blueprints_table`
- [x] `forget_removes_the_blueprint_row`
- [x] `forget_removes_child_rows_without_foreign_keys`
- [x] `active_server_round_trips_and_removes`
- [x] `active_server_path_sits_beside_the_database`

**Blocked by:** Phase 1.

### Phase 3: Server routes, scope descriptor and active-server file � ? Complete 2026-12-08
**Build:**
- `crates/fnscope-server/src/env_probe.rs` (PATH probe, bounded `--version`).
- `crates/fnscope-server/src/lib.rs`: `POST /api/workspace/create`,
  `GET /api/env/probe`, `GET /api/scopes/{id}/blueprint`,
  `GET /api/workspace/blueprint?path=...`; refresh registry after create.
- `crates/fnscope-server/src/workspace.rs`: `ScopeDescriptor.blueprint`, blueprint lookup
  in `descriptor`, empty-store config allowed, `scope_id_for_root` public.
- `WorkspaceServer::start` writes `server.json` next to the active DB; `shutdown` and
  `Drop` remove it. This covers Tauri because it already uses `WorkspaceServer::start`.

**Verify:**
- [x] `create_workspace_registers_an_empty_scope_and_returns_its_blueprint`
- [x] `create_workspace_rejects_a_name_with_a_separator`
- [x] `blueprint_route_returns_the_project_stack`
- [x] `workspace_blueprint_route_resolves_a_path`
- [x] `env_probe_reports_every_runtime_without_absolute_paths`
- [x] `stored_workspace_config_allows_zero_projects`
- [x] `workspace_server_writes_and_removes_server_json`

**Blocked by:** Phase 2.

### Phase 4: CLI create, env and MCP with active-server reuse � ? Complete 2026-12-08
**Build:**
- `crates/fnscope-cli/src/cli.rs`: `Create`, `Env`, `Mcp` variants and parser tests.
- `crates/fnscope-cli/src/main.rs`: dispatch and handlers.
- `crates/fnscope-cli/src/active_server.rs`: read/validate `server.json`, bounded health
  check, forward create and refresh.
- `crates/fnscope-cli/src/mcp.rs`: JSON-RPC loop, tools, request handler; remote mode uses
  the active server's HTTP routes, local mode uses the store.
- Add `ureq` to the CLI manifest (already in the workspace) for the bounded HTTP client.
- `fnscope create` forwards to an active server; `fnscope mcp` never binds a second port
  when one is active.

**Verify:**
- [x] `create_parses_every_flag` and `env_and_mcp_parse`
- [x] `run_create_writes_the_blueprint_and_an_empty_graph`
- [x] `create_forwards_to_a_healthy_active_server`
- [x] `stale_server_json_is_ignored_and_removed`
- [x] `mcp_initialize_and_tools_list_are_valid_json_rpc`
- [x] `mcp_create_project_then_get_and_list_round_trip`
- [x] `mcp_notifications_get_no_response`
- [x] `mcp_reports_parse_method_and_params_errors`
- [x] `mcp_remote_mode_uses_a_healthy_server`
- [x] `mcp_reuses_an_active_server_instead_of_binding`

**Blocked by:** Phase 2.

### Phase 5: UI New Project flow � ? Complete 2026-12-08
**Build:**
- `ui/src/lib/blueprint.ts`: presets, payload builder, empty-scope-safe helpers.
- `ui/src/projects/NewProjectDialog.tsx` and `index.ts`.
- `ui/src/api.ts`: `createProject`, `fetchBlueprint`, `probeEnvironment`;
  `normalizeScopeList` accepts `[]` (D-16).
- `ui/src/App.tsx`, `TopBar.tsx`, `EmptyState.tsx`, `types.ts`: entry points, refresh,
  welcome state.
- `ui/scripts/test-lib.mjs`: helper tests.

**Verify:**
- [x] `npm --prefix ui test` covers presets, freeform values, empty list and payload.
- [x] `node ui/scripts/check-ui.mjs` passes after `bash ui/build.sh`.
- [x] Browser: create a project, see it selected, see the empty-project state.
- [x] Browser: zero-project store shows the welcome state with **New project**.
- [x] Browser: a project created through the CLI appears in the open window via the 3 s
  scope poll, without resetting the selected scope.

**Blocked by:** Phase 1 (contract only; Rust phases not required for UI unit tests).

### Phase 6: Integration, simulation, drift and gate � ? Complete 2026-12-08
**Build:**
- `docs/features/blueprint-project/simulate.sh` (post-impl, real commands).
- `docs/features/blueprint-project/VERIFY-blueprint-project.md`.
- `.reports/goal-build-fnscope.md` entry.
- `docs/STATUS.md` and `docs/contract/rust-api.md` final names.
- Remove `simulate-pre.sh` after reconciliation.

**Verify:**
- [x] `bash docs/features/blueprint-project/simulate.sh` prints `BLUEPRINT_SIM_OK`.
- [x] `cargo fmt --all -- --check`
- [x] `cargo test --workspace`
- [x] `npm --prefix ui test`
- [x] `node ui/scripts/check-ui.mjs`
- [x] `bash scripts/check-culture.sh`
- [x] Drift review: no new open gap; D-16 resolved.

**Blocked by:** Phases 2–5.

## Phase Dependencies

```text
1 contract/docs
   ├─ 2 model+store ─┬─ 3 server ─┐
   │                 └─ 4 CLI/MCP ─┤
   └─ 5 UI (contract) ─────────────┴─ 6 integration/gate
```

## Test Strategy

- Store tests live in `crates/fnscope-store/src/lib.rs` under `#[cfg(test)]`, using
  `TestDir` and a temporary target directory.
- Server tests live beside the handlers, calling `router(...).oneshot(...)`; the store-backed
  template is the existing temporary-DB test.
- CLI parser tests live in `cli.rs`; handler tests call `run_create`/`run_env` directly with
  a temp DB. MCP tests call the pure request handler with an in-memory store and a fake
  probe, plus one loop test over `BufReader`/`Vec<u8>`.
- UI tests are pure-helper tests bundled by `ui/scripts/test-lib.mjs`. Component behavior is
  proven in the browser check, because the repo has no jsdom harness.
- The post-impl sim drives the real binary and a real server; it is the only end-to-end proof.

## Dependency Analysis (opensrc)

No new external dependency. The MCP server is implemented with `serde_json`, `std`, and the
existing Tokio/Axum stack. `rmcp` was considered and rejected for Feature 1: it adds a
fast-moving dependency and a second server/runtime model for four tools. Revisit when MCP
resources/prompts or protocol features beyond tools are needed.

## Rollout

Additive. The store migrates in place on open (schema 3 → 4); old databases gain an empty
`blueprints` table. `fnscope open` on an empty store now serves the welcome state instead of
exiting, which is the intended new starting flow. No flag gates the feature; the New Project
button is always visible. External agents opt in with `fnscope mcp`.

## Risk Notes

- **Store concurrency:** create writes from HTTP, CLI and MCP may overlap; the store uses a
  mutex and WAL, and create must run inside `spawn_blocking` in handlers.
- **Path safety:** `name` must be a single normal component; resolve the parent first and
  check the child stays under it. Windows drive/UNC paths need the existing `canonical_root`
  normalization.
- **MCP stdout purity:** any `println!` in the server path corrupts the protocol. Route all
  status output to stderr and test that stdout parses as JSON lines.
- **Empty store:** `stored_workspace_config` currently bails; changing it affects bare
  `fnscope` and the desktop app. Update the existing test that asserts the failure.
- **UI empty list:** `normalizeScopeList` currently throws; the App boot effect also assumes
  an initial scope. Both must handle `[]` without a compatibility fallback.
- **Two starters can race:** `fnscope mcp` resolves `server.json` before binding, but two
  processes that start in the same instant can both see no marker. The last writer owns the
  marker. This is a documented edge, not a blocker for the single desktop host; a lock file
  is the next hardening step.
- **Per-database markers:** the default store keeps `server.json`; a custom `--db` uses
  `<db file>.server.json`. This prevents two stores in one directory from overwriting the
  marker and keeps the `db` check meaningful.
- **Live UI is a 3 s poll:** an external create appears after the server registry refresh and
  the next poll. It is not a push channel; the PRD states the timing.
