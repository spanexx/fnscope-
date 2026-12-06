# VERIFY — contextual assistant mentions (prototype)

**Status:** implemented, verified, merged to `main`, and released as `v0.8.0`.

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
- Compact pass: the top bar dropped the separate AI-setup icon and drawer toggle, the scope pill
  shows only its name, the view switcher is one menu, the function action is sparkle-only, and the
  dock is 340px with no badge row or quick-prompt chips.
- Body pass: Triggered by, Inputs, Execution story and Outputs share one divided surface instead of
  separate bordered cards; code blocks wrap; pane scrollbars are visually hidden while scrolling
  still works.

## Limits

- The mention note is client-side; the server prompt is otherwise unchanged.
- No on-demand retrieval or command palette yet.

## Release

Version `0.8.0`, additive to `0.7.1`. The dock, mentions, compact header and divided story surface
are merged on `main`.
