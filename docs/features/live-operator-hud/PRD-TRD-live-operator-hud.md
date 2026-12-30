# PRD-TRD — floating Live Operator HUD

## Goal

Give the Live Operator a minimized floating surface that is the same assistant, not a second one.
The HUD is UI-only: no route, table, action verb or provider change.

## Behavioral spec

1. **One runtime.** A new `AssistantProvider` owns the drawer's conversation (`turns`), composer
   draft, mentions/include, busy/error, vision/attach, voice/listening, auto-speak, and blueprint
   audit state. `AssistantPanel` and `LiveOperatorHud` both consume `useAssistant()`.
2. **Toggle.** `ProvenanceStrip` renders an icon-only `Live Operator` button using the supplied
   `OperatorMark` with `aria-pressed`, active accent treatment when on, an accessible
   label/title, and calls `onToggleLiveOperator`. The value is
   `uiState.liveOperatorEnabled` (default false). When off, the HUD renders nothing; the drawer
   is unchanged.
3. **Collapsed icon.** When on, a circular button (44px) floats at `uiState.liveOperatorPos`,
   default bottom-right. It is draggable with pointer events, clamped to
   `[12, viewport - size - 12]` on drag and resize. A gesture <4px is a click; >=4px is a drag.
   Position persists on pointer-up.
4. **Expanded bar.** Clicking the icon (or Enter/Space) opens a compact translucent pill anchored
   to the icon: operator icon (collapse), one-line input, mic (only when a provider exists),
   speaker toggle, and exactly one `↗`. Escape collapses. The bar is draggable by its operator
   icon. The input sends on Enter; empty/busy sends are ignored.
5. **Replies.** The latest assistant turn renders `spokenSummary` text above the bar (no card
   background, subtle shadow). `confirmation-required` chips render below with Allow/Cancel;
   Allow re-runs from that chip with consent, Cancel cancels that chip and later ones. The reply
   fades after 6s when there is no pending confirmation, or immediately when the user types,
   collapses, or sends. Pending confirmations never auto-dismiss.
6. **Expand.** `↗` calls the existing `openAssistant()`; only one expand button exists. The
   session-memory layer later scrolls the drawer to the active `m<N>`.
7. **Voice/vision.** The mic uses the shared voice plugin and listening state; the HUD shows
   `Listening…` while active. Sends use the same `ask` path, so the vision gate and screenshot
   attachment are identical. No provider/backend change.
8. **Degradation.** No voice provider → no mic. `configured === false` → the same setup message as
   the drawer; no invented answer. No project → toggle disabled; HUD hidden.

### Horizontal panel resize (2026-12-30)

- The expanded Live Operator panel gains a vertical edge separator (`data-live-operator-width-handle`)
  on the anchor-facing edge: drag horizontally to widen/narrow the panel (clamped 280–760 px and
  to the viewport side room by `hudPanelLayout`), and double-click to return to automatic width
  (420 px, 560 px for long/multi-line prompts). Width persists in
  `localStorage['fnscope.liveOperatorPanelWidth']` so the reply/thread area keeps the chosen width
  across sessions; existing composer height resize is unchanged.

## Interfaces

```ts
// ui/src/assistant/AssistantProvider.tsx
export interface Turn { id: number; role: 'user'|'assistant'; content: string; mentions?: AssistantMention[]; context?: AssistantContextSummary; actions?: ActionChip[]; viewport?: boolean }
export interface AssistantRuntime {
  scope: ScopeDescriptor | null; fn: FnRecord | null; graph: FnGraph | null; neighbours: FnRecord[];
  configured: boolean | null; turns: Turn[]; question: string; setQuestion(v: string): void;
  mentions: AssistantMention[]; addMention(m: AssistantMention): void;
  include: string[]; toggleNeighbour(id: string): void;
  busy: boolean; error: string | null;
  vision: boolean; attachViewport: boolean; setAttachViewport(v: boolean): void;
  voicePlugin: VoicePlugin | null; listening: boolean; toggleVoice(): void;
  autoSpeak: boolean; setAutoSpeak(v: boolean): void;
  blueprint: BlueprintCheckResult | null; checking: boolean; blueprintError: string | null;
  applyingFix: string | null; findings: BlueprintFinding[]; severityCounts: Record<BlueprintSeverity, number>;
  ask(text: string): Promise<void>;
  allowChip(turnId: number, chipId: string): void;
  cancelPending(turnId: number, chipId: string): void;
  runBlueprintCheck(): Promise<void>;
  applyFinding(f: BlueprintFinding): Promise<void>;
}
export function useAssistant(): AssistantRuntime;
```

```ts
// ui/src/assistant/hud.ts (pure, tested)
export interface HudPoint { x: number; y: number }
export const HUD_SIZE = 44;
export const HUD_MARGIN = 12;
export const HUD_DRAG_THRESHOLD = 4;
export function clampHudPosition(point: HudPoint, viewport: { width: number; height: number }): HudPoint;
export function defaultHudPosition(viewport: { width: number; height: number }): HudPoint;
export function isHudDrag(start: HudPoint, end: HudPoint): boolean;
export function hudPresentationText(text: string): string;
export function latestReply(turns: Turn[]): Turn | null;
export function pendingChips(turn: Turn | null): ActionChip[];
```

`LiveOperatorHud` props: `{ enabled: boolean; position: HudPoint | null; onPositionChange(p: HudPoint): void; onExpand(): void }`.
`ProvenanceStrip` gains `{ liveOperatorEnabled: boolean; onToggleLiveOperator(): void }`.
`UiState` gains `liveOperatorEnabled: boolean`, `liveOperatorPos: HudPoint | null`,
`liveOperatorSpeakReplies: boolean` (default true).

## Edge cases

- Drag beyond the viewport clamps at all four edges; resize re-clamps without saving a new position
  until the user drags.
- Dragging the icon must not open the bar on pointer-up.
- A pending confirmation keeps the reply visible even after 6s; Cancel/Allow then starts the
  dismiss timer.
- The HUD must not steal focus on mount; only the expanded input focuses.
- Auto-speak failure turns the toggle off and leaves the text reply.
- Scope switch clears the conversation through the existing provider effect; the HUD re-renders
  with the new scope and no stale reply.

## Tests

- `ui/scripts/test-lib.mjs`: clamp/default position, drag threshold, presentation cleanup,
  latestReply + pendingChips, `normalizeUiState` HUD defaults/valid/invalid.
- Browser: toggle on/off, drag within bounds, click expands, send a schema command, floating
  reply + chip, Allow, `↗` opens the drawer with the same turn, zero console errors.

## Out of scope

Backend routes/tables/verbs, session persistence, message ids `m<N>`, markdown rendering in the
HUD, a second conversation, and any change to the drawer's visual design.
