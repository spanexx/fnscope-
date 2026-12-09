# PRD-TRD — blueprint-gap-checker (Feature 5)

Status: Locked
Date: 2026-12-09
Pack: blueprint-gap-checker
GRILL: `GRILL-blueprint-gap-checker.txt`
Contract: `docs/contract/rust-api.md` §20

## Product intent

Catch architectural gaps before code exists and make the fix one click away. The audit
reads ProjectBlueprint, schemas, drafts and wires, returns stable-id findings, and offers a
deterministic patch that is applied through the normal PUT routes.

## Behavioral spec

1. **Snapshot assembly** — `Store::blueprint_snapshot(root)` returns the blueprint (or
   none), every schema and every draft with edges, in creation order.
2. **Deterministic findings** — two runs over the same snapshot return identical findings
   in identical order (severity, then target id, then rule).
3. **Money float** — `Wallet.balance` typed `float` yields a `money_as_float` warning with
   a patch that changes only that field's `fieldType` to `integer`.
4. **Missing error branch** — a draft with a `mutates` edge and no errors yields a
   `mutation_without_error_branch` warning with a patch adding `UnexpectedError`.
5. **Transaction hint** — a draft with two write steps and no transaction wording yields
   `multi_mutation_transaction` on the second step.
6. **Unknown target / duplicate edge** — an edge outside the snapshot is an `error`; a
   repeated target+kind+label is a `warning`.
7. **Read-only HTTP** — `POST /api/scopes/{id}/blueprint/check` returns
   `{"findings":[…],"checked":{schemas,drafts,edges,rules}}` and writes nothing.
8. **Patch application** — applying a schema patch through `PUT .../schemas/{id}` changes
   the field type and a second check clears the finding.
9. **CLI** — `fnscope check --path` prints findings; `--json` prints the HTTP shape; a
   running server is used first.
10. **MCP** — `check_blueprint` returns the same JSON.
11. **UI** — **Inspect Blueprint** lists findings with severity and target; Apply Fix
    applies the patch and reruns; cards with findings show a badge.
12. **No findings** — an empty blueprint returns zero findings and zeroed counts.

## Technical design

- `fnscope-model`: `BlueprintSnapshot`, `BlueprintFinding`, `BlueprintPatch`,
  `BlueprintCheck`, `BlueprintCheckCounts` (camelCase).
- `fnscope-core::check_blueprint`: pure rules, deterministic ids
  (`fnd_<rule>_<target>`), ordered output.
- `fnscope-store::blueprint_snapshot`: one call over the existing lists.
- `fnscope-server`: `POST /api/scopes/{id}/blueprint/check`, `spawn_blocking`, scope
  lookup, 404/503 mapping, no registry write.
- `fnscope-cli`: `check` group with active-server forwarding and local fallback; MCP
  `check_blueprint`.
- `ui/src/lib/blueprintCheck.ts`: types, `severityRank`, target helpers;
  `fetchBlueprintCheck` in `api.ts`; Assistant panel findings list; card badges via a
  `blueprintFindings` map in NodeView/SchemaLayer/DraftLayer.

## Simulation contract

`simulate.sh` seeds a blueprint with a float money field and a wired draft with two write
steps and no errors, runs the CLI check (HTML-free JSON), asserts the three findings and
their patches, applies the schema patch through the CLI and re-checks, exercises the HTTP
route and the MCP tool, asserts the empty blueprint returns zero findings, and checks the
embedded UI markers for the Inspect Blueprint action and finding badges.

## Out of scope

Model calls, persisted findings, auto-apply, and code generation.
