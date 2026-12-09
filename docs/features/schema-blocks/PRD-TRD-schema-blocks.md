# PRD-TRD: Visual Schema Blocks & Wiring

**Slug:** schema-blocks
**Status:** Approved
**Date:** 2026-12-08

## Why This Exists

Feature 2 gave fnscope a language-neutral schema model and three ways to write it,
but the schemas are invisible in the product. A project with no functions still looks
empty, and an author who wants to shape `User` and `Wallet` has to leave the canvas
for a terminal or an MCP session.

This feature puts the data model on the Node View: Schema Blocks, directional
relations, and an inspector that edits names, fields, constraints and relations. It
also keeps the canvas live when an external agent writes through the CLI or MCP.

The value is not a prettier diagram. It is one visible source of truth for the model
the author is designing, with the same stable ids the store and every surface already
use.

## Behavioral Spec

### Scenario 1: A schema-only project is not a dead end

**Given** a stored project with zero functions and two schemas
**When** the UI opens it
**Then** the shell status is ready, the Node view is selected, and the two Schema
Blocks fill the canvas with their relation wire. No “This scope is empty” state is
shown.

### Scenario 2: Schema cards are distinct and compact

**Given** a project with schemas
**When** the Node view renders
**Then** each card has a `SCHEMA` badge, the schema name, its field count, up to three
`name: type` previews, a `+N more` marker, and its relation count. The card is
visually distinct from `FN` and `CLASS` cards.

### Scenario 3: Mixed schemas and functions

**Given** a project with schemas and at least one function
**When** a function is selected in Node view
**Then** the data-model region renders above the function reachability region,
schema wires stay inside the schema region, call edges stay inside the function
region, and Fit frames both regions.

### Scenario 4: Create a schema

**Given** a scope with no schemas or some schemas
**When** the author presses **+ Add Schema**, enters a name and one field, and saves
**Then** `POST /api/scopes/{id}/schemas` runs, the new block appears selected, and its
server-generated `schemaId` and `fieldId` are used from that point on.

### Scenario 5: Edit fields without regenerating ids

**Given** an existing schema with fields
**When** the author renames a field, changes its type, toggles required, reorders two
fields, edits a constraint, and saves
**Then** the request sends every existing `schemaId`, `fieldId` and `relationId`, the
order follows the draft, and a reload shows the same ids.

### Scenario 6: Constraints stay freeform

**Given** a field
**When** the author toggles `unique`, sets `min`/`max`, sets a default, and adds a
custom key/value rule
**Then** the saved `constraints` object contains those values with numbers, booleans
and strings preserved, and an unknown key is not rejected.

### Scenario 7: Wire two schemas

**Given** two Schema Blocks
**When** the author drags from one card’s handle and drops on the other
**Then** a relation popover appears, a `kind` (suggestion list plus freeform text) and
optional label can be set, and saving `PUT`s the source schema; the wire is drawn
with the kind and label.

### Scenario 8: Edit or remove a wire

**Given** a drawn relation
**When** the author clicks the wire
**Then** the popover opens with its current kind and label; Save updates that
relation by `relationId`, and Remove deletes it from the source schema with a `PUT`.

### Scenario 9: Protected delete

**Given** `Wallet` points at `User`
**When** the author deletes `User`
**Then** the `409` is shown inline as `Wallet (rel_…)`, the inspector stays open with
the draft and scroll position, and nothing on the canvas changes.

### Scenario 10: Live update without losing the view

**Given** an open canvas at a custom zoom, pan and selection
**When** a CLI or MCP process adds or edits a schema
**Then** the next poll updates the blocks and wires, keeping the transform and
selection. If the selected schema disappeared, its selection and inspector close
cleanly.

### Scenario 11: Editing protects the draft

**Given** an inspector with unsaved edits
**When** the 3-second poll would run
**Then** the poll is skipped. Closing or saving the inspector refreshes immediately.

### Scenario 12: Compatibility mode stays quiet

**Given** a legacy single-scope server with no schema route
**When** the workspace opens
**Then** no schema request error is shown, no Add Schema action is offered, and the
existing function UI is unchanged.

### Scenario 13: Freeform block positions

**Given** a canvas with several Schema Blocks
**When** the author drags one block
**Then** only that block moves, the others stay put, the new position is saved per
scope in UI state, and a reload restores it. A schema with no saved position is
auto-placed in the next free grid cell; a saved position always wins.

### Scenario 14: Detach and re-route a wire

**Given** a relation wire
**When** the author selects it and drags its target handle
**Then** the wire detaches from the old target, previews the new target, and on drop
updates only that relation's `targetSchemaId` with a `PUT`. Dropping on empty canvas
or pressing Delete/Backspace removes the relation without orphaned UI state.

### Scenario 15: Drop-target validation

**Given** a wire being dragged over a candidate target
**When** the target already has the same `kind` from the source
**Then** the target is red and the drop is refused with a reason. A self-relation,
an inverse relation, or a target without an `id` field is amber and allowed with a
hint; an ordinary target is accent and snaps.

### Scenario 16: Optimistic commit and rollback

**Given** a valid wire change
**When** the canvas applies it and the server returns `400` or `409`
**Then** the previous relation list is restored exactly and the server's message is
shown. A successful write replaces the optimistic record with the returned one.

### Scenario 17: Constraint pills and the Rule menu

**Given** a field with constraints
**When** the inspector renders
**Then** only active constraints appear as removable pills, `+ Rule` offers the
presets plus Custom, the custom/enum value is edited through the JSON explorer, and
the saved `constraints` JSON map is unchanged in shape.

### Scenario 18: Select, edit, resize and hover

**Given** a Schema Block
**When** the author clicks it once, double-clicks it, drags its resize handle, or
hovers it
**Then** one click selects the block and its wires without opening the drawer,
double-click opens the inspector, the footprint persists per scope and a compact card
hides its field list, and the hover popover shows every field and constraint without
covering the cards where possible. The card text reflows with its footprint:
pluralised counts, abbreviated labels when narrow, only the rows that fit, a dot-grid
canvas, and a directional `→ kind` relation pill.

## Simulation Contract

`docs/features/schema-blocks/simulate.sh` seeds a temporary database and starts the
real server, then proves the data and asset side:

```bash
# create a project with zero functions, then two schemas and a relation via CLI
fnscope create --path "$TMP/demo" --name demo --language TypeScript --db "$DB"
fnscope schema create ... User ...
fnscope schema create ... Wallet ... belongsTo User ...
# -> GET /api/scopes/{id}/schemas returns both records
# -> GET /api/scopes/{id}/fn-graph.json returns zero functions
# -> GET / serves the built UI and app.js contains the schema editor marker
# -> a CLI update while the server is live is visible on the next GET
```

The browser evidence (recorded in VERIFY) must cover:

1. open the schema-only project, see two blocks and the wire;
2. create a schema from **+ Add Schema**;
3. edit a field and a constraint, save, reload, ids unchanged;
4. drag `Wallet → User`, set kind/label, save;
5. click the wire, edit it, remove it;
6. attempt to delete `User` while referenced, read the 409 list;
7. create/update a schema via CLI or MCP and see it appear without a reload;
8. zoom/pan, then trigger an external write, and confirm the transform survives;
9. add/remove preset and custom constraint pills, save and reload;
10. single-click select, double-click edit, resize/minimize a block, and hover its fields.

## Technical Design

### Types and client

Add to `ui/src/lib/types.ts`:

```ts
export interface SchemaField {
  id: string;            // "" while drafting; server-generated on save
  name: string;
  fieldType: string;     // freeform
  required: boolean;
  constraints: Record<string, unknown>;
}
export interface SchemaRelation {
  id: string;
  kind: string;          // freeform
  targetSchemaId: string;
  label?: string;
}
export interface SchemaRecord {
  id: string;
  name: string;
  description?: string;
  fields: SchemaField[];
  relations: SchemaRelation[];
}
```

Add to `ui/src/api.ts`: `fetchSchemas(scope, signal)`,
`createSchema(scope, body, signal)`, `updateSchema(scope, id, body, signal)`,
`deleteSchema(scope, id, signal)`. `ApiError` gains an optional parsed `body` so the
delete path can read `referrers`. A missing schema route or compatibility scope
returns an empty list; any other error keeps the last good list.

### Helpers

New `ui/src/lib/schema.ts`, unit-tested through `ui/scripts/test-lib.mjs`:

- `normalizeSchemaRecord(raw)` — trims strings, keeps ids, drops malformed fields.
- `emptySchemaDraft()` / `draftFromSchema(schema)` — deep copy for editing.
- `buildSchemaPayload(draft)` — omits empty ids, preserves existing ids and order,
  keeps freeform values.
- `parseConstraintValue(text)` and `constraintsFromDraft` — boolean/number/string
  parsing for presets and custom keys.
- `formatSchemaReferrers(body)` — `Wallet (rel_owner), …` for the 409 panel.
- `layoutSchemaBlocks(schemas)` — deterministic card positions, region size and
  relation edges (`from`, `to`, `relationId`, `kind`, `label`).
- `schemaFieldPreview(schema, max = 3)` — the card’s key-field rows.

### App state and polling

`App.tsx` gains `schemas`, `schemaLoad`, `schemaSelectedId` and `schemaEditor`.
A dedicated effect fetches on scope change and polls every 3 s with the same
visibility rules as the scope poll. The refresh function is skipped while the
inspector is open; an in-flight request is aborted on scope change. A successful
update replaces the list only when the payload changed; a transient error keeps the
last good list. Status becomes `ready` when functions **or** schemas exist, and
`loading` while the first schema response is pending on an otherwise empty graph.
If functions are zero and schemas exist, the view becomes `node` once.

### Canvas

`CanvasViewProps` gains the schemas, selection, editor and callbacks. `NodeView`
renders a schema region above the function region inside the same transform:

- `layoutSchemaBlocks` positions cards in a wrapped grid with a wide column gap so
  labels fit between cards.
- A schema-to-schema SVG layer draws directional wires from the facing edges (left
  or right, depending on target position), with `kind` and optional label.
- The function reachability layout is offset below the schema region; its edges and
  hover behavior are unchanged.
- Fit uses the combined bounds; a schema poll never triggers a re-fit unless the
  user presses Fit. The existing `userAdjusted` guard stays authoritative.
- Schema cards are keyboard-focusable buttons; clicking selects and opens the
  inspector. The right-edge handle starts a pointer drag; dropping on another card
  opens the relation popover.

### Inspector

The inspector is the existing drawer slot, expanded, with a header, name,
description, ordered field rows, constraints and relations. Field rows offer name,
type input with a datalist, required, up/down and remove. Active constraints appear
as compact removable pills; `+ Rule` opens a menu for `unique`, `min`, `max`,
`default`, `pattern`, `enum` and Custom. Enum and Custom values use the existing JSON
explorer, so the stored `constraints` map keeps its freeform JSON shape. Save calls
create or update and then refreshes; Delete uses an inline confirmation. A `409` body
is rendered as a list of referring schemas and relation ids; the drawer and draft stay
open.

### Wiring

`SchemaLayer` owns the drag ghost and the relation popover. Saving a new relation
appends it to the source schema and calls `onPersistSchema(sourceId, updated)`;
editing replaces by `relationId`; removing filters it. App performs the `PUT` and
refreshes the list, so validation and status codes stay in one place.

### Spatial state

`UiState` gains `schemaPositions` and `schemaSizes`, each keyed by scope id and then
schema id. `layoutSchemaBlocks(schemas, saved, sizes)` uses a saved position and
footprint when present and otherwise claims the next free grid cell, so an external
schema gets a place without moving anything the author placed. A card drag is a
pointer gesture with a movement threshold: below the threshold it selects, above it
the selected set moves. A resize handle persists the final footprint; below the
compact thresholds the field list is hidden. Selection is `string[]`; Shift+Click
toggles a member, and a drag moves every selected card. Single click selects,
double-click opens the inspector, and the hover popover shows the full fields.

### Wire interaction and validation

`checkConnection(source, target, kind, ignoreRelationId?)` returns `valid`,
`warning` or `invalid` with a reason. Duplicate `(source, target, kind)` is invalid;
self, inverse and missing-identifier targets are warnings; everything else is valid.
For a new wire the kind is chosen after the drop, so the drag evaluates the
kind-independent checks and the form blocks Save on a duplicate. A re-route knows the
kind and evaluates all checks live. `SchemaLayer` tracks the hovered target, paints
the card border with the verdict, and shows the reason beside the cursor. A selected
wire exposes endpoint handles; the target handle starts a re-route, and empty-space
drop or Delete/Backspace removes the relation.

### Optimistic writes

App applies a relation change immediately with the previous schema captured. The
`PUT` uses the same payload builder, so every existing id is preserved. Success
replaces the optimistic record with the server record; failure restores the captured
schema and pushes `ApiError.message` (the server's exact error), then leaves the
canvas in the last committed state.

## Non-Goals

- No Draft Function/Controller blocks, AI gap-check, or code generation.
- No Rust model, store, route or MCP changes; Feature 2 is the contract.
- No schema import/export, ERD export, layout persistence or multi-canvas grouping.
- No closed enum for field types, relation kinds or constraint keys.
- No new runtime dependency for layout or drag; pointer events and SVG only.

## Out of Scope (Future)

- Function/controller authoring (Feature 4), AI suggestions (Feature 5), generated
  code (Feature 6).
- Schema versioning, migration previews and database DDL.

## References

- `GRILL-schema-blocks.txt` — locked decisions
- `simulate.sh` — canonical post-impl simulation (the pre-impl HTML preview was
  reconciled into the browser evidence and removed)
- `docs/features/schema-model/` — accepted model and routes
- `docs/contract/rust-api.md` §18
- `ui/src/views/NodeView.tsx`, `ui/src/api.ts`, `ui/src/App.tsx`
- `IMPL-schema-blocks.md` — execution plan
