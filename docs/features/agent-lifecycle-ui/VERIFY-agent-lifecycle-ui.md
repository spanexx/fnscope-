# VERIFY - Live Operator progress, multi-line composer and readable assistant

## Unit and gate evidence

- `cargo fmt --all -- --check`: clean.
- `cargo test --workspace`: 681 passed, 0 failed.
- `npm --prefix ui test`: 148 passed, 0 failed. New tests:
  - `the live ticker names the running task and action`
  - `a live thought reports its elapsed seconds and first line`
  - `a pending approval outranks the running work`
  - `a sealed turn reports Done then settles back to idle`
  - `a stuck turn needs attention instead of a clean completion`
  - `no live turn means no ticker at all`
  - `the mini-peek gets the latest four resolved rows`
  - `the floating composer grows to six rows then scrolls, and expands on demand`
  - `an empty assistant reply renders no bubble under a working scope`
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (150 source files)`.
- `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Changelog and release-note gates: valid.

## Live browser session (port 4322, sample_app copy, temp DB)

The server was built from this worktree (`ui/build.sh` then `cargo build -p fnscope`) so the served
bundle was the change under test. Console errors for the whole session: **0**.

### 1. Multi-line composer

- Pasting an 8-line prompt produced a 520 px-wide card; the textarea measured 488 px wide, 120 px
  high (six 20 px rows) with `scrollHeight = 164`, so it scrolls internally instead of clipping.
- `scrollWidth <= clientWidth`: no horizontal clipping; every line of the prompt was readable.
- The expand toggle appeared at eight lines; after clicking it the textarea grew to 164 px with
  `scrollHeight == clientHeight` (no scroll), then collapsed back.
- `Shift+Enter` inserted one newline (276 → 277 characters, 9 lines) and did not send; `Enter`
  submitted the prompt and started the turn.

### 2. Live status with the drawer closed

- The collapsed circular button rendered the attached badge and updated from SSE:
  `Thought 0s` -> `Thought 2s` -> `Tasks 0/4` -> `Tasks 1/4` -> ... -> `Tasks 2/3` -> `Tasks 3/3`,
  each with a tooltip such as `Tasks 3/3 · The task is done. Provide brief final answer...`.
- Clicking the badge opened the mini-peek above the bar: header `#s4 Tasks 3/5`, the five task rows
  with completed/in-progress/pending marks, and the latest four rows
  (`Thought`, `Tasks 3/5`, `Read src/study/grading.ts · read src/study/grading.ts (30 lines)`,
  `Thought`). The card was inside the viewport (`x=816..1136`, `y=365`) and stayed anchored while
  the ticker updated.
- At seal the badge showed `Done 1/1` with the check icon (title `Done · 1/1 tasks`); seven seconds
  later the badge was gone, leaving the surface idle with no spinner.

### 3. Assistant drawer typography and empty bubbles

Measured with `getComputedStyle` in the live drawer:

| Element | Font size | Line height |
| --- | --- | --- |
| Assistant markdown prose | 14.5 px | 22.475 px (1.55) |
| User bubble | 14.5 px | 22.475 px (1.55) |
| Thought summary | 13 px | - |
| Streamed thought detail | 13 px | 19.5 px (1.5) |

- While `#s8` was `WORKING`, the open scope contained **0** `.assistant-markdown` nodes and the
  drawer contained **0** empty bubbles; the scope showed `Thought 3s`, the running read row and
  `SCOPE OPEN · WORKING`. The reply card appeared only after the answer arrived.

## Notes

- The first live ticker read `Thought 1s · Thought` before any delta arrived; the fallback now
  drops the redundant `Thought` suffix (observed later as `Thought 2s · The user wants five
  tasks...`).
- Enrichment spent nine provider calls on the first start; the restart used the cache
  (`9 cache hits, 0 misses`) so the verification did not re-spend tokens.
- No version bump, tag or merge to `main`; the work stays on `feat/agent-lifecycle`.
