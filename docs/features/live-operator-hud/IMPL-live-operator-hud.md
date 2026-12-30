# IMPL — floating Live Operator HUD

Route: feature-pipeline, UI-only. Worktree `feat-live-operator-hud`, base `main` `9f64804`.

## Phase 0 — guardrails

- Add `HudPoint` and the three `uiState` fields with defaults and normalization.
- Add pure helpers in `ui/src/assistant/hud.ts`; tests first in `ui/scripts/test-lib.mjs`.
- No backend, contract, or `ui/dist` edit in this phase.

## Phase 1 — shared runtime

1. Create `ui/src/assistant/AssistantProvider.tsx`:
   - Move the state/effects/callbacks from `AssistantPanel` lines 126–147, 163–211, 234–336,
     338–431, 433–479 into a context provider.
   - Probe health/settings/voice on mount and `aiRevision`, not only when the drawer is open.
   - Keep the abort controller, turn sequence, chip lifecycle, takeover cancellation, voice,
     vision capture, and blueprint audit exactly as they are.
   - Expose `allowChip`/`cancelPending`; both operate by chip id on the current turn.
   - `autoSpeak` is controlled by App (`uiState.liveOperatorSpeakReplies`).
2. `AssistantPanel` becomes a consumer: keep its render tree, replace local state with
   `useAssistant()`, keep `open/onClose/mention/onOpenSettings` props, focus its textarea on open.
3. `App` wraps `AppShell` + HUD in `<AssistantProvider>` inside `ActionBusProvider`; pass
   `scope/fn/graph/aiRevision/onFindingsChange/onShowTerminal/autoSpeak/onAutoSpeakChange`.

Exit: `npm --prefix ui test` passes; source check passes; panel renders and sends as before.

## Phase 2 — HUD component

1. `ui/src/assistant/LiveOperatorHud.tsx`:
   - Collapsed circular button; pointer drag with threshold; clamp; persist on pointer-up.
   - Expanded pill with operator collapse, one-line form, mic (conditional), speaker, one `↗`.
   - Floating reply above, chips below; 6s dismiss timer that pauses for pending confirmations.
   - Keyboard: Enter/Space expand, Escape collapse, focus the input only when expanded.
   - `aria-label`, `aria-pressed`, `role="status"` for listening; reduced-motion classes.
2. Render it in `App` when `ui.liveOperatorEnabled && scope`; `onExpand={openAssistant}`.
3. Add the status-bar toggle to `ProvenanceStrip`; `disabled={!scope}`.

Exit: browser toggle/drag/expand/send/Allow/expand-drawer; zero console errors.

## Phase 3 — gate and evidence

- `npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
  `bash scripts/check-culture.sh`, `cargo fmt --all -- --check`, `cargo test --workspace`.
- Record real output in `VERIFY-live-operator-hud.md`; commit only green; push and open the
  bottom PR. Do not merge.

## File ownership

- Worker: `ui/src/assistant/{AssistantProvider.tsx,AssistantPanel.tsx,LiveOperatorHud.tsx,hud.ts}`,
  `ui/src/App.tsx`, `ui/src/components/ProvenanceStrip.tsx`, `ui/src/state/uiState.ts`,
  `ui/scripts/test-lib.mjs`.
- Orchestrator: `docs/**`, `.reports/**`, `docs/contract/rust-api.md` (no change expected), gates,
  commits, PR.
- Never touch `ui/dist`; the orchestrator rebuilds after integration.

## Delivery notes

- **2026-12-30 — icon-only status-bar toggle.** Replaced the status bar's dot-plus-label
  `Live Operator` button with an icon-only `OperatorMark` button preserving `aria-label`,
  `aria-pressed`, dynamic title, and disabled behavior; `LiveStatusStrip` no longer duplicates
  the toggle. Verification: `npm --prefix ui test` (253 pass), `npm --prefix ui run check`,
  `bash ui/build.sh`.

## Delivery notes

- **2026-12-30 — horizontal Live Operator width (D-121).** `hud.ts` adds
  `HUD_PANEL_MIN_RESIZE`/`HUD_PANEL_MAX_RESIZE`, `clampHudPanelWidth`, and shared `viewportSize`;
  new `assistant/useHudWidthResize.tsx` owns persisted width, pointer drag (direction-aware for
  left/right anchor) and `HudWidthHandle`; `LiveOperatorHud` renders the vertical edge separator
  and uses the chosen width in `hudPanelLayout`. LiveOperatorHud shrank to 530 lines (manifest
  tightened 532 → 530). Verification: `npm --prefix ui test` → 261 pass, 0 fail;
  `npm --prefix ui run check` → `UI_CHECK_OK (307 source files)`; `bash ui/build.sh`;
  `MODULARITY_OK` (786 files, 59 debt entries).

## Risks

- The provider extraction is the risky part: a missed closure would reset the conversation or
  duplicate a send. Keep `requestRef` abort and `turnSeq` inside the provider.
- The HUD must not mount a second voice listener; reuse the provider's plugin and `listening`.
- Drag listeners belong on `window` only while a gesture is active, and must be removed on
  pointer-up/unmount.
