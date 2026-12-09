# Drift review — schema-blocks (independent source audit)

Date: 2026-12-09
Auditor: independent source-audit subagent
Snapshot: `feature/schema-blocks`, uncommitted worktree; source files last written
00:41–00:44, `ui/dist/app.js` rebuilt 00:43. This report supersedes the earlier
00:39 draft at this path; the fixes that landed after that draft were re-audited.
Verdict: **Minor**

Summary counts: **contract gaps 2 · execution gaps 1 · simulation gaps 1**.
No major gap. The 10 high-risk behaviors are implemented; the residuals are one
locked self-relation rule, three indirect editor-close paths, a missing drift-log
entry for the fix batch, and non-repeatable browser evidence. `npm --prefix ui test`
was re-run in WSL Debian: **36 passed, 0 failed** (matches updated VERIFY).
`cargo` was not run, per instruction.

## Contract gaps

### C1. A self-relation can still be created by dragging a card onto itself
- Expected — `GRILL-schema-blocks.txt:65-67`: "Clicking a wire opens the same popover
  in edit mode with Save and Remove. Self-relations are allowed and are created from
  the inspector, **not by dragging a card onto itself**."
- Found — `ui/src/lib/schema.ts:357-372` returns only a `warning` for
  `source.id === target.id`; `ui/src/views/schema/SchemaLayer.tsx:236-256` treats any
  non-`invalid` verdict as a valid drop and opens the new-relation popover, where
  Save stays enabled (`SchemaLayer.tsx:754-759`). Dropping the outbound port on its
  own card therefore creates a self-relation. The inspector can also create one
  (`SchemaInspector.tsx:70-73` includes self in `targets`), which is the locked path.
  The helper test asserts only the warning (`test-lib.mjs:853-854`), not the refusal.
- Recommendation — **fix code**: refuse a self target on a new-wire drop (or in
  `checkConnection` for the drag path) while keeping inspector-created self
  relations, and add a helper test that the drag path returns `invalid`. If the
  orchestrator intends to allow drag-created self relations, record the reversal in
  `docs/drift.md` and update the GRILL answer first.

### C2. Some indirect editor-close paths do not refresh immediately
- Expected — `GRILL-schema-blocks.txt:26`: "Closing the editor refreshes immediately";
  `PRD-TRD-schema-blocks.md:105`: "Closing or saving the inspector refreshes immediately."
- Found — `App.tsx:810-816` (`closeSchemaEditor`) and `App.tsx:449-457` (`closeDrawer`,
  Escape/backdrop) now bump `schemaRefreshKey`, so those paths are fixed. But
  `focusSchema` (`App.tsx:760-767`, clicking another card while the inspector is open)
  and `mention`/`openAssistant`/`toggleAssistant` (`App.tsx:458-477`) clear
  `schemaEditor` without bumping the key. The poll only notices on its next 3 s tick
  (`App.tsx:536-540`), so an external write arriving during the editor session can
  stay invisible for up to one interval.
- Recommendation — **fix code**: extract a single `closeSchemaEditor(refresh = true)`
  helper and route all five paths through it, or bump `schemaRefreshKey` wherever
  `setSchemaEditor(null)` is called from a UI action. Add a browser assertion that
  switching from an open inspector to another card refreshes the list at once.

## Execution gaps

### E1. The fix batch landed without drift-log entries
- Expected — `AGENTS.md` ("Drift is a gate"): "A gap between the spec/contract and the
  code goes into `docs/drift.md` before the next edit. Never delete an entry to
  silence a check." The 00:39 review recommended exactly that for its findings.
- Found — `docs/drift.md` still ends at D-17 (schema-model). The current snapshot
  contains fixes for the previously logged gaps — compatibility gating
  (`App.tsx:1082,1102,1125`; `NodeView.tsx:131,438-441`), immediate close refresh
  (`App.tsx:451,815`), changed-only polling (`App.tsx:544`; `schema.ts:317-319`),
  one-shot Node pin (`App.tsx:157,602-609`), one-click wire edit
  (`SchemaLayer.tsx:483-516`), duplicate-self block (`schema.ts:342-355`; test
  `test-lib.mjs:869-870`), click-vs-drag guard (`SchemaLayer.tsx:230-235`) and old-wire
  detach (`SchemaLayer.tsx:457-464`) — with no D-18+ entry naming them.
- Recommendation — **fix docs/process**: append one `D-18` entry in `docs/drift.md`
  summarizing the eight discovered gaps and mark them `Resolved` with the real
  command output (36/36 UI tests, rebuilt bundle), keeping the original quotes.
  This is a culture gate, not a behavior failure.

## Simulation gaps

### S1. Browser evidence is manual and not repeatable/committed
- Expected — `PRD-TRD-schema-blocks.md:161-170`: "The browser evidence (recorded in
  VERIFY) must cover" eight cases; GRILL:135-143 lists the eight verification cases.
- Found — `VERIFY-schema-blocks.md:24-36` now honestly labels the browser run as
  manual, with screenshots in "the session's temporary browser storage" and no
  committed artifact; `simulate.sh:103-106` still prints "Browser evidence still
  required by VERIFY: create, edit, freeform drag + reload, wire drag/re-route/
  delete, duplicate/self/inverse hints, optimistic rollback, 409 panel, live poll."
  The sim proves routes and bundle strings only (`simulate.sh:69-101`). Its
  `grep -q 'Add Schema'` (line 84) proves the string was bundled, not that the action
  is hidden in compatibility mode; the new helper test (`test-lib.mjs:891-906`)
  covers `fetchSchemas` returning `[]`, not DOM gating.
- Recommendation — **update sim/evidence**: add a repeatable browser script (or commit
  the screenshot/log artifacts) for at least the compatibility case, create/edit/ids,
  wire re-route/delete, 409 panel and live-write/zoom case; pair the `Add Schema`
  marker with a DOM assertion or state in VERIFY that markers prove bundling only
  (VERIFY already does the latter at lines 34-36).

## Addendum coverage (GRILL lines 146-186)

- **Freeform positions — met.** `UiState.schemaPositions` is per scope and normalized
  (`uiState.ts:28-55,97-124,130-168`); `layoutSchemaBlocks(schemas, saved)` honors saved
  coordinates and claims the first free cell (`schema.ts:238-314`); the App claims new
  blocks once and writes final positions on pointer-up (`App.tsx:606-631,786-794`;
  `SchemaLayer.tsx:147-181`); click/drag uses a 3 px threshold with Shift+Click
  multi-select (`SchemaLayer.tsx:73,147-181,271-289`). Test 35 covers position
  normalization; VERIFY items 14-15 cover drag and reload.
- **Ports / new wire / re-route / removal — met after the fix batch.** Outbound and
  inbound ports exist (`SchemaLayer.tsx:648-663`); new wires open the form (`:236-256`);
  clicking a wire opens edit mode with Remove (`:483-516,747-752`); the old wire is
  hidden during a re-route (`:457-464`); empty-space drop and Delete/Backspace remove
  only that relation (`:223-262,128-139`). Residual: C1 self-by-drag.
- **Drop validation — met.** `checkConnection` blocks duplicate `(source, target,
  kind)` for all targets including self, warns on self/inverse/no-id targets, and the
  popover disables Save on `invalid` (`schema.ts:335-374`; `SchemaLayer.tsx:352-380,
  754-759`; tests `test-lib.mjs:819-870`). Reason badge follows the cursor
  (`SchemaLayer.tsx:668-681`). New wires defer the duplicate check to the form, as
  locked.
- **Optimistic rollback — met.** App applies the change before the PUT, captures the
  previous schema, restores it on failure and pushes the server `error` message;
  success replaces the optimistic record with the server record (`App.tsx:818-838`;
  `api.ts:526-543`). Browser evidence is VERIFY item 17; no automated rollback test.
- **Polling / live write — met with residual C2.** Changed-only update uses
  `schemaListsEqual` (`App.tsx:544`; `schema.ts:317-319`), the poll is skipped while
  the editor is open and aborted on scope change (`App.tsx:536-599`), the last good
  list survives a transient error (`:560-566`), and the canvas key excludes schemas
  (`App.tsx:1086`), so zoom/pan/selection survive (`NodeView.tsx:144,257-267`).

## Previously reported gaps — current status

The 00:39 draft's six contract and two execution findings are resolved in code:
compatibility Add Schema gating, immediate close refresh, changed-only polling,
one-shot Node pin, one-click wire edit, duplicate-self block, click-to-delete guard
and wire detach. Its S1–S3 remain only as the reproducibility issue above; S4 is
largely addressed (tests 35 and 36 now cover position normalization, list equality
and compatibility). VERIFY was updated to 36 tests and an explicit evidence model.

## Verdict

**Minor.** No high-risk behavior is broken: schema-only/mixed layout, stable-id
payloads, per-scope positions, ports/wiring/re-route, validation, optimistic rollback,
poll pausing, 409 referrers and compatibility gating are implemented and evidenced.
Close C1/C2/E1/S1 before treating VERIFY's "Pass" as fully reproducible.
