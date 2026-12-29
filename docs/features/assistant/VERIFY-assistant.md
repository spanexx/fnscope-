# VERIFY — bounded in-UI assistant (0.3.0)

**Status:** implemented, gated, and released as `v0.3.0`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **287 passed, 0 failed** (parser 176, CLI 30, server 36, core 23, enrich 9, model 10, store 3) |
| Assistant server tests | `cargo test -p fnscope-server` | 36 passed; includes 4 context tests + 5 route/health tests |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK` (`MANIFEST_OK: 9 functions, 8 call edges`, `SERVER_SMOKE_OK`) |
| UI tests | `npm --prefix ui test` | 7 passed, 0 failed (neighbour selection + disclosure added) |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (55 source files)` |
| Culture | `bash scripts/check-culture.sh --self-test` then `bash scripts/check-culture.sh` | `CULTURE_SELFTEST_OK`, then `CULTURE_OK` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`; `UI_CONTRACT_OK (2 functions)` |

## Server tests

`cargo test -p fnscope-server` covers:

- selected source always present in the prompt;
- immediate caller counted and named;
- unrelated function source absent;
- a direct neighbour source enters only when named in `include`;
- unknown function and empty question return HTTP 400 with no model call;
- no configured backend returns HTTP 503 with setup guidance;
- health reports `assistant.configured` both ways;
- source trimming for a function over the 12,000-char budget.

## Real browser audit

Chrome 158 headless via CDP against the real release binary on `127.0.0.1:4317`, serving the
two-scope workspace fixture:

| Scenario | Result |
| --- | --- |
| Robot trigger appears only when a function is selected | PASS; `aria-label="Ask the fnscope assistant about this function"`, `aria-expanded="false"` |
| Click opens the 380px panel | PASS; width 380, no page overflow |
| No-model setup state | PASS; names `FNSCOPE_ASSISTANT_API_KEY`, `FNSCOPE_LLM_API_KEY`, `OPENAI_API_KEY`, input disabled |
| Mobile 375 × 812 panel | PASS; width 343, inside viewport, no horizontal overflow |
| Close button restores the trigger | PASS; panel removed, trigger present |
| Console/runtime errors | none recorded |

A second run used a local OpenAI-compatible mock (not a cloud model) to exercise the real HTTP path
from the browser through the server to the backend:

- health reported `assistant.configured: true`;
- the panel showed the one-hop chip `↓ shared`;
- clicking it and then "Explain this function in plain English." produced an answer;
- the answer displayed `Context sent: selected source · 1 caller · 1 callee · 2 steps · 1 neighbour source`;
- the captured prompt contained `function alphaEntry`, `Callers (colors):`, `Steps:`, the question,
  `Requested neighbour records`, and `function shared`;
- the captured prompt contained no Beta scope text and no unrelated function;
- no console or runtime errors.

Desktop, mobile and answered-state screenshots were captured in the temporary audit directory
outside the repo; they are audit artifacts, not product assets or demo data.

## 0.5.2 presentation

A local OpenAI-compatible mock returned bold text, inline code, an ordered list, an unordered list
and a fenced block. Chrome DOM inspection after the answer reported:

- Markdown elements present: `<strong>`, `<code>`, `<ol>`, `<ul>`;
- raw markers such as `**Method guard**` absent from the rendered text;
- the assistant turn computed to `background: rgba(0,0,0,0)`, `border-width: 0px`,
  `border-radius: 0px`, `padding: 4px 0px` — no bubble or box;
- the user turn kept its accent-tinted bubble;
- no console errors.

The rendered screenshot is a temporary audit artifact outside the repo.

## 0.5.3 answer style

The system prompt is checked by a unit test: it asks for a direct answer under 120 words, at most
three supporting points, and a final `Follow-up:` line grounded in a real caller, callee or step
from the context. `cargo test -p fnscope-server` -> 49 passed.

## Model availability

No real model credential was visible in Windows or WSL at verification time. The product therefore
shipped with a first-class setup state and a 503 response rather than a fabricated answer. The
OpenAI-compatible adapter was exercised against a local mock at the HTTP boundary; a real cloud
model answer remains a post-release setup step for the user, not a code gap.

## Release

Version `0.3.0` is additive. No graph schema, existing route, store schema or invoke behavior
changed.

- CI run `47028693214` on `946fcde`: Verify, Linux, Windows x64, macOS x64 and macOS ARM green.
- Release run `47028692955`: four archives plus `SHA256SUMS` published.
- Linux archive: `sha256sum -c` -> OK; installed binary reports `fnscope 0.3.0`.
- Windows archive: `Get-FileHash` matched `SHA256SUMS`; installed binary reports `fnscope 0.3.0`.

## 0.16.0 - unified composer and editorial drawer

- Header: one row with robot, title, scope/function pill and 28px Clear Working Focus / AI setup / Close buttons; aria labels preserved.
- Blueprint: slim status bar with a compact outlined Inspect action; findings still expand below it.
- Thread: user turns are right-aligned dark pills; assistant turns are flat with a compact header carrying `#m<N>` and a context badge. `data-seq` and the HUD highlight ring are unchanged.
- Actions: completed/cancelled actions are single-line rows; only `confirmation-required` expands into the amber approval card with preview and Allow/Cancel. Neighbour pills replace the boxed Go deeper section.
- Composer: one rounded card with an auto-growing borderless textarea (`resize-none`, 140px cap), context pill, `@` latest-message reference, vision camera, conditional mic and Send/Stop. Enter sends, Shift+Enter adds a line; the old footer hints are gone. `AssistantProvider.stop()` aborts and clears busy.
- Browser graphite: 4 hydrated turns, #m1-#m4, a done `ui.switchView` row and a pending `terminal.run` approval card; composer context `clamp() · selected`; no footer hints; zero console errors. UI gate: 117 tests, `UI_CHECK_OK (138)`, `CULTURE_OK`.

## 0.16.1 - supplied assistant / Live Operator mark

- Replaced the generic bot glyphs with the supplied route-and-node mark in the top-bar Assistant button, the drawer header and every assistant message header, the AI Settings header, and the floating Live Operator button.
- The mark is the uploaded raster, not a lookalike SVG. Its black background was keyed out to a transparent PNG (corner alpha 0); the orange shape is preserved.
- Browser: visible at 16px (top bar), 14px (drawer), 12px (message), 15px (settings) and 18px (HUD) on graphite and paper with no background square; zero console errors. Gate: 117 UI tests, `UI_CHECK_OK (139 source files)`, `CULTURE_OK`.

## 0.16.2 - hidden context, single identity, sealed Execution Scopes

- **No context in a user turn.** `AssistantProvider.ask` sends the typed text as `question` and the
  mention/focus and Active context blocks as optional `activeContext` / `focus` fields. The server
  appends them to the prompt tail in the order focus, context, question and archives only
  `question`. The session route proved it: `m1` is exactly `Lets start a new project` and `m3` is
  exactly the typed long identifier, with no `Active context` text in any archived message, while
  the model prompt still carried both hidden blocks.
- **Legacy archives heal on hydrate.** `stripActiveContext` removes a leading `Active context:` or
  `The user explicitly mentions:` block (including a focus block followed by a JSON block) when
  `hydrateConversation` maps rows; the same helper sanitizes the browser history sent back to the
  model. Unit tests cover JSON-only, focus+JSON and ordinary text.
- **Wrapping.** User bubbles and assistant prose carry `min-w-0`, `break-words` and
  `[overflow-wrap:anywhere]`; scope titles wrap instead of truncating.
- **Identity.** The drawer header no longer prints `fnscope assistant`; the mark, the scope pill and
  the action icons carry identity. Assistant turns drop the `Assistant` label and keep the mark,
  `#m<N>` and the context badge.
- **Execution Scopes.** Each assistant turn with actions renders one `Execution Scope` box above its
  prose: `#sN`, `settled/steps`, one row per action chip (`data-action-chip`), and a footer. A batch
  with queued, running or approval steps is open; once every step is terminal it reads
  `Scope sealed · Exited`. Approval cards stay inside the open scope. A later batch opens `#s(N+1)`
  and never edits the sealed box.
- **Browser (graphite and paper, zero console errors).** First ask -> `#s1 EXECUTION SCOPE · TASK
  COMPLETE`, one done `ui.switchView` row, `SCOPE SEALED · EXITED`, reply `#m2` below with no
  Assistant label. Second ask -> `#s2 EXECUTION SCOPE · NEEDS APPROVAL`, approval card inside,
  `SCOPE OPEN · WAITING FOR APPROVAL`; Cancel -> `#s2 EXECUTION SCOPE · ISSUES`, `SCOPE SEALED ·
  EXITED`; `#s1` stayed byte-identical. Header text `clamp() · Default`. A long unbroken 190-char
  token gave bubble 266/266 px, paragraph 208/208 px and thread 339/339 px. Reload rehydrated both
  scopes and both user turns with no context leakage.
- **Gates.** 581 Rust workspace tests (2 new), 119 UI tests, `UI_CHECK_OK (140 source files)`,
  `CULTURE_OK`.

## 0.16.3 - collapsible Execution Scopes

- Each scope header is now a real dropdown button: a chevron, `aria-expanded`, `aria-controls` and
  the existing title, `settled/steps` and `#sN`. Clicking it hides or shows the step list; the seal
  footer stays visible, and the assistant reply outside the scope never moves or changes.
- Collapse state is keyed by turn id through the pure `toggleCollapsedScope` helper, so a batch
  keeps its open/closed state while later chips settle or hydration replaces the turn list. The
  `hidden` attribute keeps the closed step list out of the accessibility tree.
- Approval cards live in the step list, so a closed scope hides them too; reopening restores the
  card untouched. A closed scope is still sealed/open exactly as before.
- **Browser (graphite, zero console errors).** `#s1` expanded 102 px -> collapsed 52.3 px, steps
  hidden, footer `SCOPE SEALED · EXITED` still visible, reply `#m2` still visible;
  `aria-expanded` toggled true -> false -> true. `#s2` approval expanded 180.5 px -> collapsed
  64.3 px, card hidden then restored, Cancel sealed it as `EXECUTION SCOPE · ISSUES`. Thread
  339/339 px, no context leak.
- **Installed 0.16.2 evidence.** The Windows NSIS artifact of Desktop run `48735121678` was
  installed over 0.16.1. Opening the real archive hydrated `m1` as `Lets start a new project` with
  no context JSON, rendered `#s1 EXECUTION SCOPE · TASK COMPLETE` / `SCOPE SEALED · EXITED`, and
  reply `#m2` with no Assistant label; header `test1`; zero console errors.
- **Gates.** 120 UI tests, `UI_CHECK_OK (140 source files)`, `CULTURE_OK`; Rust unchanged from the
  581 workspace tests run for 0.16.2.

## 0.16.4 - durable Execution Scope ids

- A scope id is now `s<assistantSeq>`: the scope for reply `#m2` is `#s2`, the scope for `#m4` is
  `#s4`. It is derived from the archived assistant seq, so Clear Working Focus, a reload or a new
  batch can never renumber it. A local turn that has not been archived yet falls back to its render
  ordinal for that one render.
- The section carries `data-scope-id="s2"`; its step list is `scope-steps-s2`; the header chip,
  `aria-label` and title all name the same id. The scope and its reply are therefore identifiable as
  a pair (`#s2` / `#m2`).
- Unit tests: assistant turns with seqs 2, 3, 5, 6 yield `s2`, `s3`, `s5`, `s6`; hiding the first
  turn keeps `s3`, `s5`, `s6` unchanged; a blank id falls back to `s1`.
- **Browser (graphite, zero console errors).** Two asks rendered `#s2` with reply `#m2` and `#s4`
  with reply `#m4`; collapsing and reopening `#s2` kept the id; a reload rehydrated the same ids;
  thread 339/339 px; no context leak.
- **Gates.** 120 UI tests, `UI_CHECK_OK (140 source files)`, `CULTURE_OK`; Rust unchanged.

## 2026-12-29 - click-away close, HUD tasks dropdown, docked stickers

- UI tests 252 pass (`node --test ui/scripts/test-lib.mjs`), `UI_CHECK_OK (292 source files)`.
- Browser lane (temp 4315, mock LLM 4399, stamp `dd8cab627f1b36a0`):
  - HUD reply footer renders `Mock assistant reply.` + `Thread (2)` + `Full assistant`; no tall
    `[data-live-peek]` card while the reply is visible.
  - `Full assistant` opens `#fnscope-assistant-dock` fixed z-130; a pointerdown on the workbench
    header (outside dock/HUD/stickers/dialogs) closes it (`data-open=false`) and the HUD returns
    collapsed with its Reply badge.
  - Topbar assistant toggle opens the dock; pointerdown on the canvas closes it (`data-open=false`).
- Sticker placement pure tests updated: open panel pins `right = panelWidth` even with a legacy
  stored `openRight`; closed stays at viewport right or drawer clearance; drag state carries only
  vertical `startY`/`top` (no `openRight`/`startRight`).
- HUD task dropdown source assertions: `data-live-tasks-toggle`, `data-live-tasks-dropdown`,
  `tasksOpen={peekOpen}`, `hidePeekForReply`, `HudPeekCard` extracted to `LiveOperatorParts.tsx`.
- Known unrelated console line: 403 on `/api/terminal/sessions/.../output` from the fixture server.

- HUD markdown preview (stamp `722d113107799167`): mock reply containing `# Check`, a GFM table and
  `**Bold**` rendered in `[data-live-reply-markdown]` with `<h1>Check</h1>`, `<table>` (1 tbody row),
  `<strong>Bold</strong>` and no raw `| Step |` text; HUD thread assistant turns use
  `[data-live-thread-markdown]` (4 turns: user/assistant/user/assistant). Click-away still closes the
  full assistant (`open=true` -> `data-open=false` after outside pointerdown).

- Dock scroll fix: source assertions confirm `AssistantPanel` no longer calls
  `scrollIntoView(` and uses `scrollElementIntoViewInList(listRef.current, node)`;
  `scroll.ts` exports the list-only centering helper; `.ws-assistant-dock` overlay uses
  `overflow: clip`; UI tests 252 pass.
