# Drift review — schema-model (Feature 2)

Date: 2026-12-08
Reviewer: Independent drift reviewer (subagent)
Verdict: Minor Drift

Summary: Contract gaps **2** · Execution gaps **2** · Simulation gaps **7**.
The post-impl simulation prints `SCHEMA_SIM_OK` (all 12 steps), and the full gate
is green (422 Rust tests, UI green, `CULTURE_OK`). The core model, store, HTTP,
CLI and MCP behavior matches the locked design; the gaps below are error-path
and evidence-coverage gaps, not data loss or broken CRUD.

## Contract Gaps

### C1. A live 404 is treated as "route missing" and retried locally
- Expected: `docs/contract/rust-api.md` §18: "Reads and writes try the healthy
  active server first and fall back to the local store only on a transport
  failure or an absent route; a live `400`/`404`/`409` is surfaced." The GRILL
  adds: "Reads follow the same active-server-first rule so the CLI never shows a
  different store than the running UI." IMPL risk note: "a route 404 must not be
  confused with an unknown schema; fall back only when the route itself is
  absent, and surface 400/404/409 from a live server."
- Found: `crates/fnscope-cli/src/main.rs:542-545` and
  `crates/fnscope-cli/src/mcp.rs:335-338` define `route_missing` as
  `status == 404 || status == 405`, so every schema-route 404 takes the local
  fallback. Real probe: the live route returned
  `{"error":"unknown scope: project-0000000000000000"}` with 404, but
  `fnscope schema list --path <unregistered folder> --db <live db>` printed
  `Error: project is not registered: ...` from the local store (exit 1) instead
  of surfacing the server's 404. The same fallback is used by delete/update.
- Recommendation: **fix code** — distinguish a JSON 404 from an absent route
  (or probe route support) and surface the live 404 verbatim.

### C2. Structurally invalid bodies return 422, not 400
- Expected: `docs/contract/rust-api.md` §18 says POST/PUT return "400
  validation"; the PRD-TRD HTTP table says "`400` validation" and "`400`
  (incl. body/path id mismatch)".
- Found: both handlers take `Json<SchemaRecord>` directly
  (`crates/fnscope-server/src/lib.rs:760,806`), so Axum's extractor rejects a
  valid-JSON-but-wrong-shape body before the handler. Real probe against the
  running server: `{"name":"Valid","fields":[]}` -> 200; `{"fields":[]}` ->
  422; `{"name":"X","fields":"nope"}` -> 422; malformed JSON -> 400; missing
  Content-Type -> 415.
- Recommendation: **fix code** — map `JsonRejection` data errors to 400. If
  422/415 are intended, log drift and update the status table instead.

## Execution Gaps

### E1. MCP `scopeId` calls resolve locally before forwarding
- Expected: PRD-TRD MCP: "`scopeId` is used as sent. With an active server the
  call forwards to the matching route; otherwise it runs the same store
  operation locally."
- Found: `crates/fnscope-cli/src/mcp.rs:310-317` scans the local
  `store.list_projects()` and bails `no project for scope {scope_id}` before any
  HTTP request. A valid scope known only to the active server cannot be
  forwarded. Real probe: MCP `list_schemas` with an unknown scopeId returned
  `isError:true` `no project for scope ...` without contacting the route.
- Recommendation: **fix code** — forward with the supplied `scopeId`; resolve a
  root only for the local fallback.

### E2. CLI `update` requires `schema.id`, but the CLI contract says the body id is optional
- Expected: GRILL CLI: "The JSON document is exactly the HTTP body (`name`,
  `description`, `fields`, `relations`, optional `id`)" and the PRD CLI syntax
  has no separate schema-id argument for `update`.
- Found: `crates/fnscope-cli/src/main.rs:679-682` bails
  `schema update body must include its id`; `cli.rs:296` documents "Schema JSON
  with its `id`". The code choice is sensible because `update` has no path id,
  but the requirement is not stated in the CLI contract.
- Recommendation: **update docs** — state that CLI `update` requires `schema.id`.

## Simulation Gaps

Real run output (this worktree, 2026-12-08):

```text
== 1. create a project and two related schemas ==
   User=sch_18ef64ec9e59ecbb0000 emailField=fld_18ef64ec9e5a0d900001
== 2. list keeps creation order; get resolves the relation ==
== 3. update keeps ids and adds a field ==
== 4. validation and duplicate ids are refused ==
== 5. delete is blocked while referenced ==
== 6. re-scan preserves schemas ==
== 7. MCP over stdio + live HTTP ==
   ui=http://127.0.0.1:40787
== 8. HTTP statuses ==
== 9. a separate CLI forwards to the running server ==
== 10. MCP delete is blocked by a live relation ==
== 11. delete in dependency order and forget cleanup ==
== 12. no orphan schema rows and a clean marker ==

SCHEMA_SIM_OK
```

The run covers all 12 steps, including HTTP statuses, MCP stdio, live forwarding
and forget cleanup. The following PRD scenarios are not fully demonstrated by
that script; the underlying behavior is mostly covered by unit/store tests, so
these are evidence gaps rather than known failures.

### S1. Scenario 2 — only one kept field id is checked
- Expected (PRD-TRD 36-42): send the four original fields back plus `createdAt`;
  "the four original field ids are unchanged ... and a later `get` returns the
  same ids."
- Found: `simulate.sh:99-112` creates a three-field User, then sends only
  `EMAIL_ID` plus `createdAt`, dropping the other original fields. It asserts
  only `EMAIL_ID` and a field count of 2; no later `get`.
- Recommendation: **update sim** — keep every original field id and assert each
  survives, then re-read with `get`. (Or cite the store test in VERIFY.)

### S2. Scenario 3 — freeform values are not fully exercised end to end
- Expected (PRD-TRD 44-51): types `uuid`, `money`, `datetime` and custom
  `postal-code`; kind `manyToMany`; constraints `unique`, `min`, `default`,
  `tags`; every value round-trips unchanged.
- Found: the sim uses `uuid`/`string`/`money`/`datetime`, kind `belongsTo`, and
  constraints `unique`/`format`/`default`/`min`. No `postal-code`, no
  `manyToMany`, no `tags`, and no read-back equality check. The model tests
  cover freeform validation and serde, but the simulation does not.
- Recommendation: **update sim** — add the custom type, kind, `tags` constraint
  and assert the read-back object equals the sent one.

### S3. Scenario 4 — most validation classes are not simulated
- Expected (PRD-TRD 53-60): blank name, blank field name, case/space duplicate
  field names, blank `fieldType`, blank relation `kind`, an id containing `/`,
  and a relation targeting an absent schema are each refused.
- Found: `simulate.sh:115-130` tests only duplicate field names and a duplicate
  schema id. The other cases live in model/store unit tests; the sim never
  demonstrates them, and the server test only covers duplicate names.
- Recommendation: **update sim** — add one refused write per validation class,
  or state explicitly in VERIFY which cases are unit-test-only.

### S4. Scenario 6 — update does not demonstrate relation removal
- Expected (PRD-TRD 68-74): a schema with three fields and one relation is
  updated to two fields and zero relations; the removed child rows are gone.
- Found: `simulate.sh:99-112` updates a schema that has no relations and checks
  only field replacement. Relation removal is covered by the store test, not the
  sim.
- Recommendation: **update sim** — start with a relation, drop it in the update,
  and re-read to prove the relation row is gone.

### S5. Scenario 7 — blocked delete does not check the relation id or unchanged rows
- Expected (PRD-TRD 76-81): the 409 names `Wallet` and the relation id, and
  both schemas remain unchanged.
- Found: `simulate.sh:132-136` checks only that stderr contains "Wallet";
  `simulate.sh:232-234` checks only that the HTTP 409 body has `referrers`, not
  `relationIds`, and never re-reads User/Wallet to prove they are unchanged.
- Recommendation: **update sim** — assert the relation id in the 409 body and
  re-read both schemas after the refusal.

### S6. Scenario 9 — re-scan uses one relation-less schema
- Expected (PRD-TRD 89-95): a project with two schemas and a relation is
  re-scanned; schemas, fields and relations are byte-for-byte the same and the
  function list reflects the new scan.
- Found: `simulate.sh:138-145` creates one relation-less `Keep` schema, scans,
  then checks only that the list contains "Keep". No byte-for-byte comparison
  and no function-list assertion.
- Recommendation: **update sim** — create two schemas with a relation, compare
  the full list before/after, and assert the function count changed.

### S7. Scenario 11 — the three surfaces are not cross-checked on the same object
- Expected (PRD-TRD 103-108): HTTP create, CLI read, MCP update, HTTP list; all
  three surfaces report the same ids and values, and the mutation was forwarded.
- Found: `simulate.sh:147-259` does MCP create/update/list, HTTP list, and a CLI
  create forwarded to the live server. It does not read an HTTP-created schema
  from the CLI, nor compare the same ids/values across all three surfaces.
- Recommendation: **update sim** — create over HTTP, read over CLI, update over
  MCP, then list over HTTP and compare the record.

No Design Drift section: `simulate-pre.sh` was reconciled into `simulate.sh` and
removed.

## Resolution (orchestrator, 2026-12-08)

- C1 fixed: CLI and MCP now probe `GET /api/scopes`; a 404 on a listed scope is
  an absent route, a 404 on an unlisted scope is surfaced. Simulation step 9b
  proves the live unknown-scope message is shown.
- C2 resolved by docs: contract §18 and the PRD-TRD now state transport-level
  415/422 for undecodable bodies and 400 only for schema validation / id
  mismatch.
- E1 fixed: MCP forwards the supplied scopeId first and resolves a local root
  only for the fallback.
- E2 resolved by docs: the contract and PRD-TRD state that schema update
  requires `schema.id`.
- S1-S7 fixed in `simulate.sh`: all four field ids and a re-read, custom
  postal-code/manyToMany/tags, every validation class, relation removal,
  relation ids plus unchanged rows after 409, two-schema byte-for-byte re-scan
  with a function count, and an HTTP -> CLI -> MCP -> HTTP cross-check.
- Logged as D-17 in `docs/drift.md`. Final: `SCHEMA_SIM_OK`, 422 Rust tests,
  27 UI tests, `UI_CHECK_OK`, `CULTURE_OK`.
