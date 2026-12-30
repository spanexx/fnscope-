# VERIFY — floating Live Operator HUD

## Scope

UI-only. No backend route, table, action verb, provider or contract change. Worktree
`feat-live-operator-hud`, base `main` `9f64804`.

## Commands (real output)

Run in WSL Debian from the worktree root:

- `npm --prefix ui test` -> **109 passed, 0 failed**.
- `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK (135 source files, source only)`.
- `bash ui/build.sh` -> `Done`; `dist/app.js` **1,151,582** bytes, `dist/app.css` **56,762** bytes.
- `node ui/scripts/check-ui.mjs` (after build) -> `UI_CHECK_OK (135 source files)`.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Java/Rust unchanged; no cargo run for this UI-only layer.

## Browser evidence

Server served from the new `dist` on `http://172.25.126.9:4359` (WSL, `--host 0.0.0.0`), mock
OpenAI-compatible assistant returning one `blueprint.upsertSchema` and one
`blueprint.deleteSchema` action.

- Status-bar `Live Operator` toggles `aria-pressed` true/false and shows/hides
  `[data-live-operator]`.
- Icon starts at `(1014, 830)` in a 1068x900 viewport; a pointer drag to `(260, 180)` lands at
  `(238, 158)` (44px icon + 12px margin clamp) and persists.
- Clicking the icon expands the compact pill: one-line composer, conditional mic, speaker,
  one `↗`, operator collapse. Enter submits.
- `Create a User schema` ran through the ActionBus: the HUD shows the clean floating summary
  “Mapped the User schema and prepared the cleanup step.”, a **done** chip “Saved schema User”,
  and a **confirmation-required** chip for the destructive delete with Allow/Cancel. The real
  schema `User` exists in `/api/scopes/project-cc28e7f477f70f54/schemas`.
- Cancel turns the chip into `cancelled`; the done chip remains.
- `↗` opens the drawer with the same turn: “You asked Create a User schema”, the same assistant
  text, `Saved schema User`, and `Cancelled`.
- Toggling off removes the HUD; `aria-pressed=false`.
- **Zero console errors** for the final run (the earlier compatibility-scope 404s are gone).

Final visual: `.reports/live-operator-hud/hud-final.jpeg`.

## Drift and fixes found during the layer

- The provider reset keyed on `scope.id`, so resolving the legacy `default` alias to the scanned
  scope id cleared the conversation and the drawer opened empty. It now keys on the project root;
  the HUD and drawer keep the same turn across that resolution.
- The schema/links/drafts polls queried `/api/scopes/default/*` before the scoped list loaded and
  logged three 404s. The polls now skip the `default` compatibility alias. No real scope's poll
  changed.

## Risks stated honestly

- The status-bar pill is the last footer item and the footer hides overflow; at very narrow widths
  its label can clip. It fits at 1068px; a future footer overflow pass can compact it further.
- Reply auto-dismiss is 6 s from the reply, not from TTS completion (the provider does not expose a
  TTS completion signal). Pending confirmations never auto-dismiss.
- The mic is hidden when no voice provider resolves; voice was not exercised with a live Speech
  Spark provider in this layer (the existing provider path is reused unchanged).
- Drag is tested with pointer events and a real rendered icon; no separate mobile touch E2E.

## 0.15.1 — HUD yields to the full drawer

`hudVisible(enabled, drawerOpen)` separates the persisted preference from presentation. Opening the
full assistant hides the floating surface without changing `liveOperatorEnabled`; closing the drawer
brings the icon back collapsed. The status-bar toggle stays pressed while the drawer is open.
Browser evidence: toggle on → expand → `↗` → `[data-live-operator]` absent, `aria-pressed="true"` →
close drawer → icon present, no form; zero console errors. Unit test: `hudVisible` true/false matrix.

## 0.16.1 - supplied assistant / Live Operator mark

- Replaced the generic bot glyphs with the supplied route-and-node mark in the top-bar Assistant button, the drawer header and every assistant message header, the AI Settings header, and the floating Live Operator button.
- The mark is the uploaded raster, not a lookalike SVG. Its black background was keyed out to a transparent PNG (corner alpha 0); the orange shape is preserved.
- Browser: visible at 16px (top bar), 14px (drawer), 12px (message), 15px (settings) and 18px (HUD) on graphite and paper with no background square; zero console errors. Gate: 117 UI tests, `UI_CHECK_OK (139 source files)`, `CULTURE_OK`.

## 2026-12-30 — icon-only status-bar toggle

- `ProvenanceStrip` renders the status-bar Live Operator toggle as an icon-only `OperatorMark`
  button (`data-live-operator-toggle`, `aria-label="Live Operator"`, `aria-pressed`, dynamic
  title, active accent styling). The assistant panel's `LiveStatusStrip` no longer carries a
  duplicate toggle or invoke-mode readout.
- Verification: `npm --prefix ui test` → 253 passed, 0 failed (includes SSR assertion that the
  status bar has no visible `Live Operator` text); `npm --prefix ui run check` →
  `UI_CHECK_OK (294 source files)`; `bash ui/build.sh` → assets rebuilt.

## 2026-12-30 — horizontal width resize

- Pure `clampHudPanelWidth` bounds (`0` auto, 280–760) are unit-tested; ui-state tests unchanged.
- Source guards verify `HudWidthHandle` (`data-live-operator-width-handle`, vertical separator,
  aria-label), `useHudWidthResize` localStorage persistence/drag listeners, and
  `LiveOperatorHud` wiring `widthResize.begin(event, panel.width, panel.alignRight)`.
- Gates: `npm --prefix ui test` → 261 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (307 source files)`; `bash ui/build.sh` → rebuilt `ui/dist`;
  `bash scripts/check-modularity.sh` → `MODULARITY_OK` (786 files, 59 debt entries; LiveOperatorHud
  530 lines, manifest tightened 532 → 530).
