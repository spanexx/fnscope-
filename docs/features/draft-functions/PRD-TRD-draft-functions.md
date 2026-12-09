# PRD-TRD — draft-functions (Feature 4)

Status: Locked
Date: 2026-12-09
Pack: draft-functions
GRILL: `GRILL-draft-functions.txt`
Contract: `docs/contract/rust-api.md` §19

## Product intent

Bridge data and behaviour before code exists. A developer or external agent outlines a
controller/service/function as a draft: typed inputs, ordered steps, return type, error
branches, and wires to the Schema Blocks it reads or mutates. Drafts are first-class,
persistent, addressable by stable ids, and visible on the same Node View canvas as
schemas — without touching scanned `FnRecord`s.

## Behavioral spec

1. **Create a draft** — `POST /api/scopes/{id}/drafts` with a minimal body
   `{"kind":"controller","name":"POST /checkout"}` returns `201` and a record with a
   generated `dfn_` id, empty inputs/steps/errors/edges and `module` omitted.
2. **List** — `GET .../drafts` returns `{"drafts":[...]}` in creation order; a missing id
   on update/delete is `404`.
3. **Update replaces children atomically** — `PUT .../drafts/{fnId}` replaces inputs,
   steps and edges in one transaction; supplied `inp_`/`stp_`/`fse_` ids and the draft
   id are preserved; omitted children are removed.
4. **Stable ids** — a create with `inputs:[{"name":"amount"}]` generates an `inp_` id
   once; a later update that echoes it keeps it. A missing child id is generated; a
   client-supplied unsafe or duplicate id is `400`.
5. **Validation** — blank name/kind/input name/input type/step title/edge kind or an
   edge whose `fnId` differs from the draft id is `400`.
6. **Duplicate create** — a `POST` carrying an existing `id` is `409` and does not
   overwrite.
7. **Protected schema delete** — deleting a schema targeted by a draft edge is `409`
   with `referrers` (schema relations) and `draftReferrers` (`fnId`, `name`, `edgeIds`).
   Draft edges alone block deletion.
8. **Re-scan survival** — `upsert_graph` changes `functions`/children only; every draft,
   its inputs/steps and edges remain byte-identical.
9. **Forget cleanup** — deleting the project removes all four draft tables.
10. **3-surface parity** — the same create/list/update/delete works through HTTP, CLI
    (`fnscope draft …`) and MCP (`list_drafts`, `create_draft`, `update_draft`,
    `delete_draft`). CLI/MCP join a healthy active server first and fall back to the
    local store only on a transport failure or absent route; live `400/404/409` surfaces.
11. **Canvas** — Node View renders a DRAFT FN block per draft (badge + kind + name +
    `N inputs · N steps`), grouped by `module` inside a labelled container. Blocks drag
    freeform per scope, resize/minimize, single-click select, double-click open the
    inspector, and hover shows a scrollable popover with inputs, steps, returns and
    edges.
12. **Wiring** — dragging from a draft port to a Schema Block opens the edge dialog
    (`reads/mutates/creates/deletes/Custom`); saving adds an edge and draws a dashed
    wire from the draft to the schema. A duplicate edge is rejected with a warning.
13. **Editor** — the drawer edits name, kind, module, description, inputs, steps,
    returns and errors; Save creates/updates then closes and refreshes; Delete confirms
    inline. The poll is paused while the editor holds a draft.
14. **Live external writes** — a CLI/MCP create/update/delete appears on the canvas
    within one poll interval without resetting zoom, pan or selection.
15. **Empty state** — a project with no drafts but schemas shows the existing schema
    canvas; draft UI appears only when drafts exist or **Add Draft** is pressed.

## Technical design

### Model (`fnscope-model`)

`DraftFnRecord`, `DraftFnInput`, `DraftFnStep`, `FnSchemaEdge` exactly as contract §19,
with `normalized`, `ensure_ids`, `validate` following `SchemaRecord`'s pattern. Id
prefixes: `dfn_`, `inp_`, `stp_`, `fse_`; URL-safe alphabet `A-Za-z0-9_-`.

### Store (`fnscope-store`)

Store schema 6. Tables:

```text
draft_functions(project_id, id, kind, name, module, description, returns, errors_json, sort)
draft_fn_inputs(project_id, fn_id, id, name, field_type, required, default_value, sort)
draft_fn_steps(project_id, fn_id, id, title, detail, sort)
fn_schema_edges(project_id, id, fn_id, target_schema_id, kind, label, sort)
```

`errors` is a JSON array of strings. `create_draft`/`upsert_draft`/`list_drafts`/
`get_draft`/`delete_draft` as contract §19. `delete_schema` gains draft referrers.
`forget` deletes the four tables.

### Server (`fnscope-server`)

Four scoped routes, `spawn_blocking`, registry refresh, status mapping `400/404/409/503`
and the existing `{"error":...}` body. The schema-delete `409` body adds
`draftReferrers`.

### CLI / MCP (`fnscope-cli`)

`DraftCommands` mirroring `SchemaCommands`, JSON bodies from inline/`@file`/stdin,
active-server forwarding via `active_server::scoped_request`, local fallback. Four MCP
tools registered beside the schema tools.

### UI

- `ui/src/lib/drafts.ts`: normalization, draft ⇄ payload, empty draft, ids, input/step
  helpers, `checkDraftEdge`, `layoutDraftBlocks` (saved positions + sizes), module
  grouping, `draftEdgeLabel`.
- `ui/src/lib/types.ts` + `ui/src/api.ts`: typed records and
  `fetchDrafts/createDraft/updateDraft/deleteDraft`.
- `ui/src/state/uiState.ts`: `draftPositions`, `draftSizes`, normalizers, equality.
- `ui/src/views/drafts/DraftLayer.tsx`: module containers, cards, resize, hover, port,
  edge wires and dialog. Reuses the Feature 3 gesture patterns.
- `ui/src/drafts/DraftInspector.tsx`: drawer.
- `App.tsx`: draft state, 3 s poll (pause while editor open), selection, editor open,
  save/delete, positions/sizes, auto-claim, delete cleanup.
- `NodeView.tsx`/`props.ts`: render the draft layer in the same transform below/above
  schemas, extend the layout bounds so Fit includes drafts.

## Simulation contract

`simulate.sh` seeds an empty project, then proves: model ids and validation; store CRUD
order, child replacement, duplicate, blocked schema delete with draft referrers, re-scan
survival and forget cleanup; HTTP CRUD + status codes; CLI local CRUD and forwarding;
MCP tools; UI helper normalization/layout/edge rules; the embedded UI asset markers for
the draft layer/inspector; and a live CLI rename picked up by the running server.

## Out of scope

AI gap checking, code generation, file writes, package installs, and mapping drafts onto
scanned functions. Those are Features 5 and 6.
