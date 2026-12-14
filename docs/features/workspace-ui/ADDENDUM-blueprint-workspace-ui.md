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

**Follow-up 2026-12-14 (D-35).** React portals keep the React tree for event bubbling, so a
dialog appended to `document.body` still reached `NodeView.onPointerDown`; the canvas captured
the pointer and the dialog's Save/Cancel click was retargeted to the canvas. `canvasGestureFor`
now requires the native target to be a descendant of the viewport, and interactive children
(cards, popovers, controls, wire paths) still opt out. Regression test:
`canvas gestures never start from a portal dialog or an interactive card`. The pointer guard
applies to touch pinch too. Verified with a real `Input.dispatchMouseEvent` click in Chromium
against a rebuilt server: Save and Cancel now receive the full pointerup/click and close the
dialog. The Tauri WebView reproduced the original retarget; the branch build is installed for
operator confirmation.

## Layer 3 — terminal containment and detachable panels

**Problem.** The terminal is a fixed dock, but the document and flex children did not all pin
`overflow`/`min-height`, so a tall or maximized terminal could shift the header/footer. Panels
could not leave their slot, and a second monitor had no way to hold the assistant.

**Design.**

- `html`, `body` and `#root` are `height: 100%; overflow: hidden; margin: 0`; `.ws-shell`,
  `.ws-body`, `.ws-canvas`, the explorer, drawer and assistant dock all carry
  `min-height: 0; min-width: 0`. The terminal keeps a header/footer-bounded `max-height` and its
  maximized rule pins `top` to the header.
- Closing the terminal clears `terminalMaximized`, and the app re-clamps `terminalHeight` against
  the live viewport on `resize`.
- `UiState.panels` stores `{ mode: 'docked' | 'floating' | 'window', bounds }` for `assistant`,
  `terminal` and `inspector`. `normalizePanelStates` rejects a bad panel without touching the
  other two; `clampPanelBounds` keeps a floating frame inside the viewport and above the minimum
  size.
- `DetachablePanel` renders docked as a passthrough, floating as a fixed draggable/resizable
  frame with Dock/Pop Out/Close and persisted bounds (rAF during the gesture, commit on pointerup),
  and window as nothing in the main shell. Floating bodies drop their fixed/docked CSS so the
  terminal, assistant and inspectors fill the frame.
- Assistant and Terminal headers gain Float/Pop Out buttons; the Inspector gains the same controls
  in a slim drawer toolbar. Browser mode hides the native pop-out.
- Tauri gains `core:webview:allow-create-webview-window`, `core:webview:allow-webview-close`,
  `core:window:allow-set-focus` and a capability match for `fnscope-panel-*`. `createPanelWindow`
  invokes the v2 webview window command with the same loopback origin and `?panel=<id>`.
- `panelSync` carries `{scopeId, selectedId, draftSelectedIds, schemaSelectedIds, view, theme}` on
  `fnscope-workspace-sync`; malformed messages are dropped. A pop-out posts `hello` and receives
  the current snapshot, and posts `panel-closed` on `beforeunload` so the main window re-docks.
  A lost window is repaired to `docked` on the next launch.
- A `?panel=` window renders one surface only: CSS hides the top bar, explorer, canvas, provenance
  and unrelated panels, and the selected panel fills the window.

**Acceptance.** Terminal open/resize/maximize/close never moves the header or footer; closing
clears the maximized flag; a viewport resize re-clamps. Assistant and Terminal float, drag, resize,
dock and keep bounds; in Tauri they open one native window each and the main slot collapses until
the window closes. Selection/view/theme changes reach the pop-out and the close event re-docks.
Pure tests cover panel defaults, clamping, validation, sync normalization and UI-state fallback.
