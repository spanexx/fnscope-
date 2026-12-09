# VERIFY — schema-blocks (Feature 3: Visual Schema Blocks & Wiring)

Status: Pass
Date: 2026-12-09
Scope: Node View schema layer, inspector, wiring, freeform canvas state, live sync.
No Rust model, store, route or MCP change.

## Gate results

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `FNSCOPE_PYTHON=/usr/bin/python3 cargo test --workspace` | **422 passed, 0 failed** |
| UI helper tests | `npm --prefix ui test` | **38 passed, 0 failed** |
| UI build | `bash ui/build.sh` | `dist/app.js` rebuilt |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (92 source files)` |
| Culture gate | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Post-impl simulation | `bash docs/features/schema-blocks/simulate.sh` | `SCHEMA_BLOCKS_SIM_OK` |

UI helper growth: 27 -> 38 tests (schema normalization, payload ids, drafts,
constraints, referrers, layout, saved positions, connection rules, list equality,
compatibility, the UI-state position/size normalizers, pill labels, preset parsing,
size clamping and compact thresholds).

## Evidence model

- **Automated:** 422 Rust tests, 36 UI helper tests, `simulate.sh` route/asset checks,
  the culture gate and the source check.
- **Manually observed in the in-app browser (2026-12-09):** the full canvas flow
  against the real server at `127.0.0.1:4324` (five schemas), `127.0.0.1:4325`
  (fresh project, zero schemas) and the final build at `127.0.0.1:4329`. Two
  screenshots are committed as evidence:
  `.reports/schema-blocks/schema-only-canvas.jpeg` and
  `.reports/schema-blocks/protected-delete-409.jpeg`. The remaining steps were
  observed live: create/edit, drag, wire, re-route, delete, a CLI write on the next
  poll and the 409 panel.
- **Bundle markers** in `simulate.sh` prove the strings were built into `app.js`; they
  do not prove reachability. Behavior claims below rest on the helper tests and the
  manual browser run.

## Code evidence

1. **Schema-only project** — App status is ready when functions **or** schemas exist;
   `CanvasViews` renders `NodeView` with `fn = null`; the canvas shows the schema
   region full height. Browser: `5 schemas · 1 relation · 0 functions`, no empty state.
2. **Distinct cards** — `SchemaLayer` cards carry a `SCHEMA` badge, field/relation
   counts, up to three field previews and `+N more`; ports are separate elements.
3. **Mixed view** — function reachability is offset below `schemaRegionHeight` and
   shares the transform and Fit; unchanged function cards still hover and select.
4. **Create** — `SchemaInspector` POSTs the same payload, the response id selects the
   new block. Browser: created `Product` in a populated project, and created `Note`
   from the empty `fresh` project; saving flipped the status to ready and rendered
   the new block.
5. **Stable ids** — `buildSchemaPayload` sends existing ids and omits empty ones;
   browser renamed `User` to `Account`, added a constraint and confirmed the API kept
   `sch_user`, `fld_id` and `fld_email`.
6. **Constraints** — presets plus custom key/value parse booleans, numbers, JSON and
   text; browser saved `default: member` and read it back.
7. **Wire** — drag from the outbound port to a card, choose kind/label, PUT the source;
   browser created `Wallet → Account` and the API stored the relation.
8. **Wire edit/remove** — selecting a wire shows endpoint handles; the target handle
   re-routes, empty-space drop and Delete remove it. Browser: re-routed
   `Wallet → Product`, then dropped the target on empty canvas and verified an empty
   relation list; Delete on a selected wire removed another relation.
9. **Protected delete** — inspector keeps the draft and scroll position, renders
   `Wallet (rel_owner)` from the 409 body. Browser verified the panel and open drawer.
10. **Live sync** — a CLI `schema create` appeared on the open canvas after the poll;
    an external `Coupon` claimed a free cell without moving saved blocks.
11. **View preservation** — a poll does not re-fit; a manual drag marks the canvas
    adjusted; zoom stayed at 64% across external writes. A reload restored the saved
    freeform position (`Account` at scene `213,134`).
12. **Draft protection** — the schema poll is skipped while `schemaEditor` is set.
13. **Compatibility** — `fetchSchemas` returns `[]` for a compatibility scope, the
    Explorer and empty canvas pass no Add Schema callback, and `NodeView` hides the
    toolbar action through `schemaEnabled`. Helper test:
    `a compatibility scope never requests schemas`.
14. **Freeform positions** — `layoutSchemaBlocks` honours saved coordinates and claims
    the first free cell for a new block; the App effect saves each new block once.
    Browser: dragging `Account` moved only `Account`; `Wallet` stayed put; reload kept
    the position.
15. **Multi-select** — Shift+Click toggles ids; dragging a selected card moves the
    whole selected set. Browser: `Account` and `Wallet` both moved by the same delta.
16. **Drop validation** — `checkConnection` blocks duplicate `(source, target, kind)`
    and warns for self, inverse and missing `id`. Browser: dragging onto `Account`
    showed `Duplicate belongsTo relation` and disabled Save; re-routing onto `Product`
    showed the `no id field` warning and was allowed.
17. **Optimistic rollback** — App applies the relation before the PUT, captures the
    previous schema, restores it on failure and pushes the server message. Browser:
    deleted the target via CLI before saving; the 400 text appeared and Wallet's
    relations stayed empty.
18. **Constraint pills and Rule menu** — the field row renders only active constraints
    as removable pills; `+ Rule` adds `unique`, `min`, `max`, `default`, `pattern`,
    `enum` or Custom; enum/custom values use the JSON explorer. Browser: added
    `unique`, `min: 3`, a custom `validate: isEmail`, removed one, saved and reloaded
    with the same JSON map.
19. **Select, resize, hover** — single-click selects without opening the drawer,
    double-click opens it, the bottom-right handle persists a footprint, compact cards
    hide the field list, and the hover popover lists fields/types/constraints inside
    the viewport. Browser: single-click selected Account and its wire only;
    double-click opened the inspector; resizing below 84px hid the fields and survived
    reload; hover showed every field and constraint.
20. **Seamless resize and canvas reading** — the resize gesture runs on window
    listeners with one paint per frame, slides a clamped axis' origin, and commits on
    release; the card reflows its text (plural counts, abbreviation, row budget) and
    the canvas shows a transform-aligned dot grid with a `→ kind` pill.
    Browser: eight-step drag moved 1:1, reversing after the 140x56 clamp answered on
    the next step, the final 369x166 footprint persisted, `1 field · 1 relation`
    rendered without wrapping, and single-click/double-click stayed distinct.

## Simulation output

`simulate.sh` seeds a zero-function project with `User` and `Wallet` through the CLI,
starts the real server, and checks:

- both schemas and the `belongsTo` relation on `/api/scopes/{id}/schemas`;
- an empty `functions` array on the graph route;
- the served page and `app.js` contain `data-schema-layer`, `data-schema-port`,
  `schemaPositions` and `Add Schema`;
- a live CLI rename to `WalletV2` is visible on the next GET and keeps `rel_owner`;
- deleting `User` returns `409` with the relation id.

It prints `SCHEMA_BLOCKS_SIM_OK` and removes its database, process and port.

## Documentation and drift

- `docs/features/schema-blocks/` holds the GRILL, PRD-TRD, IMPL, pre-impl preview and
  this VERIFY.
- The addendum decisions are recorded in the GRILL: freeform positions, detachable
  wires, smart validation and optimistic rollback.
- `README.md` still describes the feature as unreleased; no version bump was made.
- The pre-impl HTML preview remains until the final reconciliation step.

## Post-review fixes

The independent drift review found six contract and three execution gaps; all were
closed before commit:

- **Compatibility** — Add Schema is gated by `scope.compatibility` at the Explorer,
  empty canvas and Node toolbar; `addSchema` refuses directly. A helper test covers
  the no-request path.
- **Close refresh** — Cancel/X/Escape, focusing another card, invoking a function and
  opening the assistant all bump the refresh key when they close the inspector, so
  the list reloads immediately instead of waiting for the next tick.
- **Self-relations** — the GRILL was amended to match the later addendum: a self
  target is allowed from the inspector and by dropping a wire on the same card, with
  a `Self-relation` warning (D-19).
- **Changed-only poll** — `schemaListsEqual` skips the state write when the normalized
  list is unchanged, so the position effect and canvas do not re-render every 3 s.
- **One-click wire edit** — clicking a wire selects it and opens the edit popover in
  one action; the selection and endpoint handles remain.
- **Duplicate self-relation** — the duplicate `(source, target, kind)` check now runs
  for self targets too; a helper test asserts the block and the ignore-id edit case.
- **One-shot Node switch** — a per-scope ref pins the first load to Node once; the
  user may then choose another view without being snapped back.
- **Handle click vs drag** — a pointer-up without crossing the movement threshold is
  a selection, never an empty-space delete; the old wire is hidden during a re-route.
- **Runtime guard** — a drawer-close effect referenced `selectedFn` before its
  declaration, which threw a temporal-dead-zone error in the minified bundle. The
  effect was moved below the declaration; the final build opens with zero console
  errors at `127.0.0.1:4329`.

## Known limits

- A duplicate relation is blocked only when the kind is known; for a brand-new wire
  the kind is chosen after the drop, so the block happens in the form.
- Source endpoint re-routing is not implemented; the target endpoint is.
- Positions are per browser origin; the desktop shell persists them through
  `ui-state.json`, while a different localhost port has its own localStorage.
- No layout undo/redo and no group/container blocks.

## Verdict

Pass. Every original and addendum scenario has automated, route/asset, or manually
observed browser evidence, the split is named above, and the existing 422-test Rust
suite is unchanged.
