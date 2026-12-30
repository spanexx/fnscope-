# Goal: assistant has shared, undoable control of the workspace stage

Date: 2026-12-24
Model policy (user instruction): `opencode/hy4-flash-free` only for this session, including every subagent.

## Contract

- **Outcome** — The assistant can point the user to specific functions/schemas/drafts, bring them into view, pick and isolate a scope, and be directed back from the canvas; the user can see, click, undo and archive that pointing.
- **Acceptance evidence** (proposed under delegated authority; locked per slice in its GRILL):
  - Rust unit tests for every additive contract field and new tool's validation, permission and observation.
  - UI unit tests for camera fit, stage application, undo and inline pointer rendering.
  - A live browser walkthrough proving: an off-screen target is brought into view; ordered pointers render together; reply pointers are clickable; a graph-shaped scope dims/hides the rest; Undo restores; a user canvas selection becomes the assistant's active scope.
  - Gates on the integrated tree: `cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`, `bash scripts/check-culture.sh`, `bash scripts/check-surfaces.sh`, plus the project's UI source check.
  - Two independent critic probes with real runtime evidence at the end of every wave.
- **Scope** — Additive `ScreenSnapshot` fields, additive `UiCommand` tools, a dedicated stage/camera module in `ui/src`, a dedicated graph-scope module in `fnscope-core`, GRILL/PRD-TRD/IMPL + decision record + drift entries. No breaking JSON schema, no changes to locked decisions 0001-0009, no release tags.
- **Authority** — Delegated for reversible design and decomposition decisions inside this contract. Human gates (commit, push, PR, merge, release) stay with the user; `AGENTS.md` says agents never commit or merge.
- **Budget** — One diagnostic wave, then one implementation slice per wave; at most two attempts per failure class before reporting a blocker.
- **Stop conditions** — Hard human gate, locked contract change needed, scope expansion, rules conflict, repeated failure, or budget exhaustion.

## Process

Route: `goal-stack-delivery` -> `feature-pipeline` (new capability, no locked GRILL yet).
Isolation: one worktree per implementation slice; `App.tsx`, the contract and the shared docs are serial locks.

## Iterations

### 1 — 2026-12-24T00:00 (diagnostic wave, no code edits)

Action: wrote this contract; dispatched three read-only scouts on disjoint file sets to establish the exact defects and the full context of each slice.
Verification: `bash scripts/check-culture.sh` -> `CULTURE_OK`; `npm --prefix ui test` on Windows -> `UI_TEST_OK` (196 pass, 0 fail). WSL `npm --prefix ui test` failed on esbuild `@esbuild/win32-x64` in shared `ui/node_modules`; Windows is the working UI test lane for this session.
Verdict: pass (diagnosis complete; baseline numbers recorded)
Failure class: none
Pivot: none

Scout synthesis (root cause, not feature absence):
1. No camera awareness anywhere on the server; `ScreenSnapshot` has no camera/visible/stage fields, and `ui-ack` snapshot is untyped `Option<Value>`.
2. `app.highlight` forces `setView('node'|'story')` and only sets transient warn rings; no ordered trail, dim/isolate, camera fit or undo.
3. `CanvasViews` is keyed on `${scopeId}:${selectedId}`, so every selection remounts `NodeView` and resets zoom/pan.
4. Scope control is split: `app.focus` resolves in browser only, `workspace.setFocus` is server-only; `resolve_boundary` supports only five structural levels.
5. No clickable reply pointers, no highlight/scope/camera in `exportSession.ts`; marquee selects schemas/drafts only, not function nodes.

Decomposition (isolated slices, one per wave):
- Slice 1 `feat/stage-point-camera`: `app.point` + camera/stage in snapshot + typed ack + undo + no view hijack + stable camera.
- Slice 2: reply-anchored clickable pointers and session archive.
- Slice 3: shared working set and user lasso handshake.
- Slice 4: `app.isolate` + `crates/fnscope-core/src/graph_scope.rs` (path/subset scopes).
- Slice 5: guided tours, live gaze, scope suggestions.

Autonomous decisions: slice order and module isolation recorded in `docs/features/assistant-stage-control/GRILL-assistant-stage-control.txt` and `docs/decisions/0010-shared-workspace-stage.md` (worktree at `../fnscope-worktrees/fnscope/feat-stage-point-camera`, branch `feat/stage-point-camera`). Rejected alternative: extending `app.highlight` in place with new fields, which would have broken locked contract names and mixed stage logic into `App.tsx`.
Rule conflict surfaced: `recursive-improvement` calls for committing and stacking PRs; `AGENTS.md` says agents never commit or merge. `AGENTS.md` wins; this run stops with reviewed work in the isolated worktree and no commit or push.

### 2 — 2026-12-24T00:10 (Wave 0 critic synthesis)

Critics spawned (model policy: `opencode/hy4-flash-free#high` only, per user instruction; this deviates from recursive-improvement's distinct-model critic rule because the user restricted the session to one model):
- Critic 1 (Behavior & Experience, subagent `ses_d5a61e145ffenH34ocmhUVBn91`): **FAIL** — baseline defects confirmed. Runtime evidence: `npm --prefix ui test` (196/196), scratch `critic-live-control.test.mjs` (3/3; snapshot keys=33, forbidden camera/stage/undo/trail/visibleNodeIds=0, served handler=397 B), live release binary probes on `tests/fixtures/sample_app` (`/api/health` 200, `/api/scopes` 200, `/api/tools` 404, `/api/agent/catalog` 404, `PORT_LISTENERS_AFTER_STOP=0`), source catalog `CATALOG_NAMES=60`, `MATCHING_NAMES=0`.
- Critic 2 (Reliability & Edge Cases, subagent `ses_d5a61e133ffeuM8NN1oC9XZ6Pi`): **ERROR** — "OpenCode Go is active. Switch to an OpenCode Go model to keep going." Refused to switch model (user mandate). Probe re-run in-session on `opencode/hy4-flash-free` with scratch `critic2-reliability.test.mjs`: **FAIL** (3/3 assertions proving the defect): `A_KEYS=11 FORBIDDEN_PRESENT=0 LINE_LEN=247`; `B_FIT={"zoom":1.6,"x":240,"y":220}`; `C_NODE_IDS=["fn-a","s1"]`.

Ranked findings:
- `[P0]` No camera verb and no camera/visible/stage fields in snapshot or snapshot line; `app.highlight` teleports the view (397 B handler), never aims.
- `[P0]` NodeView transform is private and destroyed on selection (`CanvasViews` key includes `selectedId`), and camera helpers have no target-to-viewport conversion.
- `[P1]` `/api/tools` and `/api/agent/catalog` are absent from the prebuilt release exe (stale artifact) — live tool verification requires rebuilding all three surfaces; ack `snapshot` is untyped `Option<Value>`.
- `[P2]` No undo/history for stage moves.

Decision & why: Slice 1 GRILL already addresses all P0/P1/P2 items with `app.point`, additive typed `camera`/`stage` snapshot, typed ack validation, one custom camera-fit event (preserving NodeView isolation instead of lifting transform into App.tsx as Critic 1 suggested), key fix, and Undo. Recorded in `docs/features/assistant-stage-control/GRILL-assistant-stage-control.txt` and `docs/decisions/0010-shared-workspace-stage.md`.

Next: implement Slice 1 in worktree `../fnscope-worktrees/fnscope/feat-stage-point-camera`, then run scoped + full gates and Wave 1 critics.
