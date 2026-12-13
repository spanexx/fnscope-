# PRD-TRD - Live Operator progress, multi-line composer and readable assistant

## 1. Multi-line floating composer

- The floating composer is a `<textarea rows={1}>`, not an `<input>`.
- Height starts at one row, grows with content to six visible rows, then scrolls internally
  (`overflow-y: auto`, `overscroll-contain`).
- A compact chevron toggle appears once the content exceeds six rows; expanded shows up to
  sixteen rows, collapsed returns to six.
- The floating card widens from 380 px to 520 px once the text wraps or contains a newline, capped
  at `calc(100vw - 64px)`, so the whole prompt is visible without horizontal scrolling.
- `Enter` submits; `Shift+Enter` inserts a newline; IME composition never submits.
- The send/voice/read-aloud/drawer controls stay reachable below the textarea.

## 2. Live status

One pure projection, `deriveLiveStatus(turns, now)`, picks the newest assistant turn with events
(the active `#sN`) and returns:

- `phase`: `working`, `approval`, `complete` or `issues`;
- `label`: the ticker text;
- `badge`: the short collapsed-button text;
- `tasks`, `done`, `total`;
- `recent`: the latest four resolved timeline rows;
- `sealed`, `sealedAt`.

Label rules, in order:

1. Pending approval: `Waiting for approval · <preview first line or resource>`.
2. Sealed and stuck/interrupted/failed: `Needs attention`.
3. Sealed complete: `Done · <done>/<total> tasks` when tasks exist, else `Done`.
4. Tasks exist: `Tasks <done>/<total> · <latest action or thought line>`.
5. A working thought: `Thought <elapsed>s · <first line of the thought>`.
6. Otherwise: `Working · <latest row label>`.

The floating bar renders the label in a ticker row; the collapsed circular button renders the
badge as an attached pill. A sealed status stays visible for six seconds, then the surface returns
to idle; a spinner is never shown without text.

Clicking the ticker or badge toggles a mini-peek card above the bar with the task checklist and
the latest four rows. Escape and an outside pointer close it.

## 3. Typography and empty bubbles

- `.assistant-markdown`: 14.5 px, line-height 1.55; headings scale with it.
- User bubble prose: 14.5 px at 1.55.
- Thought summary and detail, tool rows: 13 px at 1.5; shell tails 11.5 px.
- Scope/task/group labels and badges (`#mN`, `#sN`, durations, `Output N lines`, approval state):
  11.5-12 px.
- An assistant turn renders no bubble while its content is empty; the scope and its live rows stay
  visible, and the reply bubble appears as soon as text arrives.

## Tests

- `deriveLiveStatus`: task/action label, thought seconds, approval label, sealed `Done` and
  `Needs attention`, six-second visibility window, and `null` when no turn is active.
- Composer geometry: `composerHeight` clamps to 1-6 rows and to the expanded maximum;
  `composerWide` is true for a wrapped or multi-line prompt.
- Empty-bubble predicate: empty content is hidden; non-empty content renders.

## Acceptance

1. Pasting a multi-line prompt shows every line; the container widens; both Enter modes behave.
2. With the drawer closed, the floating bar and the collapsed badge update from SSE events and
   open the mini-peek with tasks and the latest rows.
3. The drawer shows 14.5 px prose, 13 px thoughts/tools, and no empty `#mN` card under a working
   scope.
4. All existing gates stay green; the version, tags and `main` do not move.
