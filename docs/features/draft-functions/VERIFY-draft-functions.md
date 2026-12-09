# VERIFY — draft-functions (Feature 4)

Status: Pass
Date: 2026-12-09
Pack: draft-functions
Contract: `docs/contract/rust-api.md` §19
Simulation: `simulate.sh`

## Gate evidence

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `cargo test --workspace` | 440 passed (model 25, store 25, server 116, CLI 62 + 212 unchanged) |
| UI helper tests | `npm --prefix ui test` | **47 passed** |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (101 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Simulation | `bash docs/features/draft-functions/simulate.sh` | `DRAFT_FUNCTIONS_SIM_OK` |

## Scenario evidence

1. **Create** — minimal `POST` returned `201` with a generated `dfn_` id (sim step 3).
2. **List** — `{"drafts":[…]}` in creation order; CLI `draft get` read the same record
   (sim steps 5 and 7).
3. **Update replaces children** — the second `PUT` dropped fields and the new child list
   was the only one returned (store test `upsert_draft_replaces_children_and_keeps_ids`).
4. **Stable ids** — `inp_amount`, `stp_charge` and `fse_wallet` survived the update and
   the live CLI rename (sim steps 4 and 9).
5. **Validation** — blank names/kinds/types and an edge owned by another draft are
   rejected by the model and the route tests.
6. **Duplicate create** — `POST` with an existing id returned `409` (sim step 5).
7. **Protected schema delete** — deleting `sch_wallet` returned `409` with
   `draftReferrers:[{fnId,name,edgeIds}]`; the inspector renders
   `draft POST /checkout (fse_…)` (sim step 6; D-24).
8. **Re-scan survival** — store test `drafts_survive_a_graph_rescan` keeps every row.
9. **Forget cleanup** — the forget test asserts all four tables are empty.
10. **3-surface parity** — HTTP, CLI and MCP round-trip the same draft (sim steps 4, 7, 8).
11. **Canvas** — draft cards, `DRAFT FN` badge and the `CHECKOUTMODULE` container render;
    a second `SERVICE` draft joined `BILLINGMODULE` (browser).
12. **Wiring** — dragging the port to Wallet opened the edge dialog; `mutates · balance`
    saved and drew a dashed wire; repeating it warned "Duplicate mutates edge to this
    schema" and did not add a row; the wire reopened for edit/delete (browser).
13. **Editor** — Add Draft created `PUT /refund` with an input, a step and `Refund`
    returns; saving closed the drawer and updated the canvas (browser).
14. **Resize/minimize/hover** — 160×72 turned the first card compact; the second card's
    373×228 footprint survived a reload; hover listed inputs, steps, returns, errors and
    edges in a scrollable popover (browser).
15. **Live external writes** — an external `PUT` renamed a draft to `PUT /refund v2` and
    the canvas showed it on the next poll without losing selection (browser).
16. **Empty state** — a project with schemas but no drafts still renders the schema
    canvas and offers Add Draft.

## Browser checklist

- Add Draft → name/kind/module/input/step/returns → Save creates the block. **Pass**
- Two drafts in one module render inside one labelled container. **Pass**
- Resize below the compact threshold hides the preview; footprint survives reload. **Pass**
- Hover shows inputs, steps, returns, errors and edges; popover stays on screen. **Pass**
- Drag a draft port onto Wallet, save `mutates · balance`, see the dashed wire. **Pass**
- Repeat the same wire: warning, no duplicate row. **Pass**
- Click the wire, edit the label, delete it. **Pass**
- Delete the wired schema: 409 panel lists the draft and edge id. **Pass**
- External rename appears within one poll. **Pass**
- Zero JavaScript console errors (only the intentional 409 network log). **Pass**

## Counts

- UI source files: 92 → 101.
- Rust tests: 422 → 440.
- UI helper tests: 38 → 47.

## Screenshots

Archived under `.reports/draft-functions/`:
- `canvas-drafts.png` — schema cards, module containers, dashed draft wire.
- `schema-409.png` — protected delete listing the draft and edge id.
