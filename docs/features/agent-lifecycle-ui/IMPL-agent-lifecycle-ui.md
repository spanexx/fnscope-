# IMPL - Live Operator progress, multi-line composer and readable assistant

## Pure helpers

- `ui/src/assistant/hud.ts`
  - `COMPOSER_LINE_HEIGHT` (20 px), `COMPOSER_MAX_ROWS` (6), `COMPOSER_EXPANDED_ROWS` (16).
  - `composerRows(scrollHeight, expanded)` clamps the measured height to 1-6 rows, or 1-16 when
    the explicit expand toggle is on.
  - `composerWide(value, rows)` widens the card for a wrapped or multi-line prompt.
  - `showsComposerToggle(contentRows)` shows the expand control only past six rows.
- `ui/src/assistant/liveStatus.ts`
  - `deriveLiveStatus(turns, now)` walks back to the newest assistant turn with events, projects
    the same rows the drawer uses (`executionScopeEventMeta`, `scopeEventSteps`, `scopeTasks`) and
    returns `phase`, `label`, `badge`, tasks, the latest four rows, `sealed` and `sealedAt`.
  - Label priority: pending approval, sealed issues (`Needs attention`), sealed complete
    (`Done · N/N tasks`), task progress, thought seconds, generic working.
  - `liveStatusVisible(status, now, holdMs)` keeps an open turn visible and a sealed one for
    `COMPLETION_HOLD_MS` (6 s), so a completion is readable and then the surface is idle.
- `ui/src/assistant/scopes.ts`: `showsReplyBubble(content)` is the single rule for rendering an
  assistant message card.

## `LiveOperatorHud.tsx`

- The composer is a textarea with `rows={1}`; a layout effect measures `scrollHeight`, sets the
  height in 20 px line steps, and flips `overflow-y` to `auto` only past the row cap.
- Enter submits; Shift+Enter inserts a newline; IME composition never submits. A visible Send
  button mirrors Enter.
- The card is 380 px at one line and 520 px once the prompt wraps or contains a newline, capped at
  the viewport; the reply card and the mini-peek live in the same bottom-anchored column so they
  never overlap a taller composer.
- The live ticker is a button in the card header; the collapsed circular button renders the short
  badge as a sibling button (never nested) on the open side of the circle. Both toggle the
  mini-peek; an outside pointer or Escape closes it.
- A one-second clock re-renders the elapsed thought while a turn is open; a single timeout wakes
  the surface for the completion hold, so no timer runs while idle.
- The mini-peek shows the task checklist and the latest four rows.

## `AssistantPanel.tsx` and `input.css`

- `.assistant-markdown` prose is 14.5 px at 1.55 line-height; h1/h2/h3 scale to 18/16/14.5 px.
- User bubbles and the composer are 14.5 px at 1.55; interim messages 14 px.
- Thought summary/detail and tool rows are 13 px at 1.5; shell tails and output drawers 11.5-12 px;
  task rows 12 px; scope/task/group badges and durations 11.5-12 px.
- An assistant turn renders its message card only when `showsReplyBubble(turn.content)` is true, so
  a working `#sN` never carries an empty `#mN` card; the bubble appears the moment text arrives.

## Tests

`ui/scripts/test-lib.mjs` bundles `liveStatus.ts`, the new HUD helpers and the scopes predicate and
covers: task/action label, thought seconds and first line, approval precedence, `Done` plus the
six-second window, `Needs attention`, no-ticker idle, the latest four rows, composer row clamps and
wide detection, toggle threshold, and empty-reply suppression.

## Scope

UI-only on `feat/agent-lifecycle`. No server, store, event or API change; no version, tag or `main`
movement before the live browser check.
