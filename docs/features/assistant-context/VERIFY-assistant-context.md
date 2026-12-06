# VERIFY — contextual assistant mentions (prototype)

**Status:** prototype verified in the isolated `feature/ai-context` worktree.

## Evidence

| Check | Result |
| --- | --- |
| UI build | `app.js` 460 KB, `app.css` 31 KB |
| UI helper tests | 7 passed |
| UI source check | `UI_CHECK_OK (59 source files)` |
| Browser | Chrome in-app tab on `127.0.0.1:4312`, no console errors |

## Browser scenarios

- Default load: no Assistant dock, no Invoke drawer.
- Clicking a step mention adds the `Step 1` chip; the composer is empty and focused.
- Clicking an input mention adds `Input x`; both chips remain.
- Removing a chip is offered through `Remove <label> from context`.
- Sending “What should I watch here?” shows the question with `Step 1` and `Input x` chips beneath
  it, then a Markdown answer and the bounded context line.
- Opening the Assistant toggle closes Invoke; opening Invoke closes Assistant.
- Hover-only mention icons stay out of the default visual surface.
- Compact pass: the top bar dropped the separate AI-setup icon, the function action is sparkle-only,
  the dock is 340px with no badge row or quick-prompt chips, and canvas cards use tighter padding
  and spacing.

## Limits

- The mention note is client-side; the server prompt is otherwise unchanged.
- No on-demand retrieval or command palette yet.
- Not merged or released.
