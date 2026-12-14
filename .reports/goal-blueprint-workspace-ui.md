# Goal contract — blueprint workspace UI (2026-12-14)

Source: the operator's three-part prompt delivered in session on 2026-12-14.
Driver: `goal-stack-delivery` with the `orchestrator` and `stacked-delivery` skills.
The repo has no `.agents/skills/goal/SKILL.md`, so the documented equivalent is used:
the goal loop is this contract plus the ledger in `.reports/goal-build-fnscope.md`, and
each item runs the `feature-pipeline`-lite lane (docs, implementation, tests, gate, PR).

## Outcome

An authored Blueprint should be inspectable everywhere it can be inspected, the Node
canvas should read as a designed flow instead of connector spaghetti, and a panel
(Terminal, Assistant, Inspector) should never distort the workspace or trap itself
inside one window.

1. **Draft views** — selecting an ungenerated draft in Story and 1-Hop renders a full,
   interactive draft story (header, contract, numbered steps, connected blocks, inline
   audit findings); an empty Story selection with drafts/schemas shows a clickable
   Blueprint Overview instead of a blank canvas.
2. **Node canvas** — deterministic left-to-right swimlanes for entry/validation drafts,
   service drafts and schemas; right-out/left-in Bezier ports; kind-coloured edges with
   labels hidden until hover/selection; 1-hop isolation at 0.25 opacity; marquee,
   Shift-click and Alt-drag subtree move; rAF-batched drags committed on pointerup;
   `Auto-Arrange` persists clean positions.
3. **Panels** — strict viewport containment so the terminal can never push the header
   or footer off-screen; a unified `DetachablePanel` with docked/floating/window modes
   and persisted bounds; native Tauri pop-out windows at `/?panel=<id>` that share the
   in-process server and sync scope, selection and theme through a BroadcastChannel,
   re-docking automatically when the OS window closes.

## Result (2026-12-14)

- Layer 1: `feat/blueprint-draft-views` / PR #43 — Story and 1-Hop draft renderers,
  Blueprint Overview, `draftStory` resolver. 155 UI tests.
- Layer 2: `feat/node-swimlane-canvas` / PR #44 — `blueprintLayout`, swimlanes,
  Auto-Arrange, side-aware wires, 1-hop focus, marquee/shift/Alt-drag, rAF. 162 UI tests.
- Layer 3: `feat/detachable-panels` / PR #45 — containment, terminal reset/clamp,
  `DetachablePanel`, panel state/bounds, Tauri pop-outs and workspace sync. 167 UI tests.

Browser evidence on the nine-block hotel blueprint: three swimlane columns; Auto-Arrange
persisted; resting labels absent; hover dimmed non-neighbours and revealed labels; marquee
and Shift selected across kinds; Alt-drag moved the downstream subtree; terminal stayed
between header/footer while open, maximized and closed and cleared the maximized flag;
Assistant/Terminal/Inspector floated, dragged, persisted and docked; `/?panel=terminal`,
`/?panel=assistant` and `/?panel=inspector&scope=default&kind=schema&id=sch_room` each
filled the window with the correct surface and zero console errors.

## Evidence

- UI tests in `ui/scripts/test-lib.mjs` for every new pure rule (layering, edge
  targets, panel bounds, isolation sets).
- `npm --prefix ui test`, `npm --prefix ui run check`, `bash scripts/check-culture.sh`,
  `cargo fmt --all -- --check`, and `cargo test --workspace` on the integrated tree.
- `ui/dist` rebuilt and served by the rebuilt Rust server.
- Browser walk: a 9-block hotel blueprint across Story, 1-Hop, Split, Raw, Node with
  zero blank screens and zero console errors; Auto-Arrange, port direction, label
  reveal, 1-hop dimming, marquee/shift/Alt-drag observed.
- Tauri walk: terminal open/resize/maximize/close without header/canvas distortion;
  Assistant and Terminal floating and popped out; selection/scope/theme sync; close
  restores the dock.
- Screenshots and command output under `.reports/blueprint-workspace-ui/`.

## Scope

Owned paths: `ui/src/views/`, `ui/src/lib/`, `ui/src/components/`,
`ui/src/state/uiState.ts`, `ui/src/terminal/Terminal.tsx`, `ui/src/input.css`,
`ui/src/App.tsx`, `ui/dist/`, `apps/desktop/src-tauri/capabilities/default.json`,
`ui/scripts/test-lib.mjs`, this run's docs and report.

Not in scope: Rust store/server/model changes, codegen behaviour, the assistant
protocol, and any new HTTP route. If a required piece is missing (for example a
server-side draft-to-draft edge), the UI resolves what the data model can express and
the gap is recorded in `docs/drift.md` instead of inventing a wire format.

## Authority and decisions

Inside the delegated authority:

- **D-UI-1:** the three items ship as three stacked PRs in the prompt's order because
  item 2 builds on item 1's `CanvasViewProps` additions only additively, and item 3
  touches a disjoint panel surface. Each layer branches from the previous head.
- **D-UI-2:** draft-to-draft `calls` are resolved by matching an edge's
  `targetSchemaId` against draft ids first and schema ids second. The store currently
  validates edge targets against schemas only, so the UI is forward-compatible and the
  limitation is logged as a drift entry for the server lane (D-34).
- **D-UI-3:** swimlane columns are derived from naming and topology, not from a new
  persisted field: no incoming draft calls or entry/validation naming → column 0;
  other drafts → column 1; schemas → column 2. A saved position always wins; the
  layout only fills the gaps, and Auto-Arrange writes explicit positions.
- **D-UI-4:** edge labels are hidden at rest and revealed on hover/selection; this is
  presentation, not data, so no edge is ever lost.
- **D-UI-5:** floating panel bounds are stored per panel in `UiState` and clamped to
  the viewport on read and resize; Tauri pop-outs are only offered when
  `isDesktopShell()` is true.
- **D-UI-6:** the workspace sync channel is named `fnscope-workspace-sync`; it carries
  the six fields the prompt names and ignores malformed messages.

Stop and surface if: a locked contract name must change, a gate stays red for a reason
outside the UI, or the Tauri permission set cannot be widened without a security
review.

## Budget

- Three implementation layers, serial; one full gate per layer; the final gate once
  on the integrated head.
- Model: the orchestrator implements; no paid child escalation. Reviewer/critic
  separation happens only if a layer becomes high-risk; otherwise the orchestrator
  records a self-review with the diff and gate evidence, which is the documented
  serial-lane exception used by earlier runs.
- Every wait bounded; servers started detached; no background process left running.
