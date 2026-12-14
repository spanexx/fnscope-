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

To be filled by the layer 2 commit: layered layout in `blueprintLayout.ts`, side-aware
ports, kind colours, label reveal, 1-hop isolation, marquee/shift/Alt-drag, rAF and
Auto-Arrange.

## Layer 3 — terminal containment and detachable panels

To be filled by the layer 3 commit: strict overflow containment, terminal height reset,
`DetachablePanel` modes and bounds, Tauri pop-out permissions and workspace sync.
