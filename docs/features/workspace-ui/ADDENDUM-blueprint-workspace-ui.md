# Addendum — blueprint workspace UI (2026-12-14)

Source: the operator's three-part prompt of 2026-12-14. Goal contract:
`.reports/goal-blueprint-workspace-ui.md`. Ledger entry 104 in
`.reports/goal-build-fnscope.md`.

The pack `workspace-ui` owns `ui/src/views`, `ui/src/lib`, `ui/src/components`,
`ui/src/state`, `ui/src/input.css` and `ui/src/App.tsx`, so this addendum is the
origin record for the three layers rather than a new pack slug.

## Layer 1 — draft rendering in Story and 1-Hop

**Problem.** `resolveSelection` already returns `{ kind: 'draft' }`, but `StoryView` and
`MapView` fell through to `if (!fn) return null`. Selecting an authored block produced a
blank canvas while Split and Raw rendered it correctly.

**Design.**

- `ui/src/lib/draftStory.ts` resolves an edge target against drafts first and schemas
  second, dedupes verbs and labels per target, derives incoming draft callers, marks
  entry drafts and filters audit findings to the selected draft (including step findings
  whose step belongs to it). These are pure and unit-tested.
- `DraftStory` renders the header, `Draft · Not yet generated` badge, module pill,
  quick actions (`Open in Split`, `Open in Node`, `Generate Code` when the server can
  plan), the inputs table (name/type/required/default), return type, declared errors,
  numbered step cards, clickable connected-block chips and inline audit findings.
- `DraftMapPane` renders the 1-hop layout: incoming draft callers and inputs, the
  draft card with counts, and outgoing draft/schema links with verbs.
- `ScopeStory` gains a clickable Blueprint Overview: drafts (entry first) and schemas
  with their counts. An empty Story selection therefore lists the authored stack
  instead of a blank canvas.
- `CanvasViewProps` gains `blueprintFindings` and `onViewChange`; `App` passes the
  latest audit and `setView`. No new route or store change.

**Acceptance.** One draft selected: `[data-draft-story]` / `[data-draft-map]` present,
all sections rendered, every chip moves the selection, Split/Node buttons change the
view. No draft selected with drafts or schemas present: the overview lists every block.
`npm test` covers target resolution, collision precedence, incoming callers, entry
classification, finding scope and input rows.

## Layer 2 — Node canvas swimlanes, ports and multi-select

**Problem.** Schemas and drafts were laid out as two independent grids (`layoutSchemaBlocks` and
`layoutDraftBlocks`), so authored flows read as a data block with a detached draft block. Wires
could leave the left edge, every edge label was always on, and only same-kind multi-drag worked.

**Design.**

- `ui/src/lib/blueprintLayout.ts` is the one deterministic layout: column 0 holds
  validation/entry drafts (`validate*`, handlers, controllers) and root blocks without service
  naming; column 1 holds service/orchestration drafts (`create*`, `transition*`, `calculate*`, …)
  or anything with an incoming draft call; column 2 holds schemas. Rows are refined by barycenter
  sweeps over real draft edges and schema relations, with 360 px column steps and 36 px gaps.
  A data-only scope starts its schema column at the left edge.
- `NodeView` uses the swimlanes whenever any block in the scope lacks saved coordinates, and
  keeps saved positions otherwise. `Auto-Arrange` recomputes the swimlanes and persists every
  block at once, so a later manual drag cannot snap back to the computed layout.
- Wires are side-aware: outbound leaves the right edge, inbound enters the left edge, and the
  curve is a horizontal cubic Bezier. The port row follows a matching field when the hint names
  one, otherwise the card centre. Colours come from `blueprintEdgeTone` (calls blue, writes
  amber, reads teal, relations slate) and full labels appear only when an endpoint is focused or
  selected.
- `isolationIds` gives the focus plus its direct neighbours; every other block and wire is
  painted at `opacity-25`. Hovering a card or wire sets the focus, so 1-hop dimming and label
  reveal share one state.
- Multi-select: plain drag on empty canvas is a marquee (Space+drag and middle-drag still pan),
  Shift-click toggles ids in the existing separate schema/draft lists, Alt-drag expands the card
  to its downstream subtree (`downstreamIds`), and every pointer move is coalesced to one rAF
  paint shared by both layers; `pointerup` persists all positions through `onMoveSchemas` and
  `onMoveDrafts`.
- `App` keeps the opposite kind's selection on additive schema/draft clicks and exposes
  `onMarqueeSelect` so a box can replace both lists truthfully.

**Acceptance.** On the nine-block hotel blueprint, Node opens in three swimlanes, `Auto-Arrange`
persists them, every wire leaves right and enters left, resting labels are absent, hovering a
card dims its non-neighbours and reveals its labels, and marquee/Shift/Alt-drag behave as
described. Pure tests cover column classification, column positions, data-only offset,
downstream reachability, isolation, label reveal and colour families.

## Layer 3 — terminal containment and detachable panels

To be filled by the layer 3 commit: strict overflow containment, terminal height reset,
`DetachablePanel` modes and bounds, Tauri pop-out permissions and workspace sync.
