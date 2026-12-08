# VERIFY — schema-model (Feature 2: Schema Model & Storage)

Status: Pass
Date: 2026-12-08
Scope: model, SQLite store, HTTP routes, CLI, MCP. No UI block, no code generation.

## Gate results

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `FNSCOPE_PYTHON=/usr/bin/python3 cargo test --workspace` | **422 passed, 0 failed** |
| UI helper tests | `npm --prefix ui test` | 27 passed, 0 failed |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (89 source files)` |
| Culture gate | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Post-impl simulation | `bash docs/features/schema-model/simulate.sh` | `SCHEMA_SIM_OK` |

Test growth: model **15 -> 20**, store **12 -> 19**, server **111 -> 113**, CLI
**55 -> 58**. Parser, core and enrich counts are unchanged.

First full-suite attempt reported five Python runner tests as "no Python 3
interpreter" while the machine was loaded; the same 17 Python tests pass with
`--test-threads=1` and `cargo test -p fnscope-server --lib` passes again at default
parallelism. The runner's preflight probe is bounded at three seconds, so a cold
interpreter start under load can be misread as absent. The green run above names the
interpreter explicitly with the documented `FNSCOPE_PYTHON` override; no feature code
changed for this. A first `npm --prefix ui test` also failed because the fresh
worktree had no `ui/node_modules`; `npm --prefix ui ci` and `bash ui/build.sh`
produced no source or `ui/dist` diff.

## Behavior evidence

1. **Create in order** — store test
   `schemas_create_list_and_get_in_creation_order`; simulation steps 1-2.
2. **Stable ids across update** — store test
   `upsert_replaces_children_and_keeps_position_and_kept_ids`; simulation step 3
   keeps all four original field ids, adds `createdAt`, then re-reads with `get`.
3. **Freeform values** — model test
   `schema_accepts_freeform_types_kinds_and_constraints`; simulation uses `uuid`,
   `money`, `datetime`, custom `postal-code`, kind `manyToMany`, and the `unique`,
   `default`, `min` and `tags` constraints, then reads them back.
4. **Validation** — model tests
   `schema_rejects_blank_and_duplicate_fields` and
   `schema_rejects_unsafe_ids_and_blank_relation_kinds`; server test
   `schema_routes_report_status_codes_for_bad_input` returns `400`; simulation step 4
   refuses a blank name, field name, `fieldType`, relation kind, an id with `/`, an
   unknown target, duplicate field names and a duplicate schema id.
5. **Duplicate create** — store test
   `duplicate_schema_id_is_reported_without_overwriting`; HTTP `409` in simulation
   step 8; CLI non-zero in step 4.
6. **Update replaces children** — store upsert test and simulation step 5b: a Note
   relation is removed, its field id survives, and a re-read has no
   `targetSchemaId`.
7. **Delete blocked** — store test
   `delete_is_blocked_by_another_schema_but_not_by_a_self_relation`; CLI step 5 names
   `Wallet` and the relation id and re-reads both schemas; HTTP step 8 returns `409`
   with `referrers`/`relationIds` and re-reads both records.
8. **Delete in dependency order** — simulation steps 10-11 delete the child before
   the parent on both MCP and CLI; the `schemas` list ends empty.
9. **Re-scan survival** — store test `schemas_survive_a_graph_rescan`; simulation
   step 6 creates two schemas with a relation, compares the full list before and
   after a real scan byte-for-byte, and proves the function count is now non-zero.
10. **Forget cleanup** — store test `forget_removes_the_blueprint_row` counts zero
    rows in all three tables; simulation step 11 checks the same by project id, and
    step 12 proves no orphan rows remain.
11. **Three surfaces agree** — simulation step 9c creates a schema over HTTP, reads
    the same id and field id over CLI, updates it over MCP, then lists it over HTTP;
    step 9 also proves a separate CLI process forwards to the running server.
12. **Migration** — store test
    `schema_four_store_gains_the_schema_tables_and_keeps_blueprints` starts from a
    v4 database, keeps its blueprint row, gains the three tables and reports
    `schema_version = 5`.
13. **Contract stability** — `FnGraph` and `schemaVersion: "1.0.0"` are untouched;
    `upsert_graph` never deletes schema rows; existing blueprint, workspace, invoke
    and scope tests still pass.

## Simulation output (recorded)

```text
== 1. create a project and two related schemas ==
   User=sch_... emailField=fld_...
== 2. list keeps creation order; get resolves the relation ==
== 3. update keeps every id and adds a field ==
== 4. validation and duplicate ids are refused ==
== 5. delete is blocked while referenced, and nothing changes ==
== 5b. update removes a relation row ==
== 6. re-scan preserves two schemas and their relation byte-for-byte ==
== 7. MCP over stdio + live HTTP ==
== 8. HTTP statuses ==
== 9. a separate CLI forwards to the running server ==
== 9b. a live 404 is surfaced, not retried locally ==
== 9c. the same record crosses HTTP, CLI and MCP ==
== 10. MCP delete is blocked by a live relation ==
== 11. delete in dependency order and forget cleanup ==
== 12. no orphan schema rows and a clean marker ==
SCHEMA_SIM_OK
```

The simulation uses a temporary database and removes it, the MCP child and the
marker on exit.

## Documentation and drift

- `docs/contract/rust-api.md` §18 records the additive types, routes, store
  operations, CLI and MCP tools.
- `docs/features/schema-model/simulate-pre.sh` was reconciled into the canonical
  `simulate.sh` and removed; the PRD-TRD reference was updated.
- `README.md` documents `fnscope schema` and the four new MCP tools.
- `docs/STATUS.md` carries the feature note.
- The independent drift review is recorded in
  `.reports/2026-12-08-drift-schema-model.md`; its two code gaps and sim-evidence
  gaps were fixed before commit and logged as D-17 in `docs/drift.md`.

## Known limits

- Relation targets must be created first; a forward reference is rejected by
  design. Self-relations are allowed.
- Schema display names are not unique; ids are the identity.
- Malformed JSON and wrong-shape bodies are rejected by the transport (`415`/`422`)
  before schema validation, which remains `400`; this is documented in the contract.
- The store migration is forward-only; older binaries ignore the new tables but
  are not expected to run against a v5 database.

## Verdict

Pass. Every PRD-TRD scenario has a test or simulation step, the additive contract
holds, and the full gate is green.
