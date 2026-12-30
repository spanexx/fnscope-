# VERIFY — API workbench

Date: 2026-12-29
Lane: WSL Debian toolchain + Windows Chromium browser lane against a loopback hospitality mock.

## Automated gates
| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean (run as part of each build) |
| Store tests | `cargo test -p fnscope-store -- --test-threads=1` | **113 passed, 0 failed** |
| Workbench unit + HTTP tests | `cargo test -p fnscope-server api_workbench -- --test-threads=1` | **8 passed, 0 failed** (substitution, auth kinds, assertions, captures, scenario pass/fail skip, load stats, limits, store round-trip/masking) |
| Modularity | `bash scripts/check-modularity.sh` | `MODULARITY_OK: scanned 728 files, 59 debt entries (hard cap 450 lines)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (283 source files)` |
| UI tests | `node --test ui/scripts/test-lib.mjs` | **248 passed, 0 failed** |
| Server dev build | `cargo build -p fnscope` | `Finished dev profile` |
| Browser evidence server | `fnscope open tests/fixtures/sample_app --db <tmp>/test.db --host 0.0.0.0 --port 4316 --no-watch` | live on 4316, no console errors in final fresh-tab run |

## Browser lane (fresh Chromium tab, clean console)
Mock API: loopback hospitality server (`GET /rooms|/guests`, `POST /bookStay`, bearer-protected
`POST /checkInGuest|/checkOutGuest`, `DELETE /reservations/:id`, `?delay=` for slow-handler tests).

Locked hard known checks and observed results:
1. **Endpoints send** — baseUrl `http://127.0.0.1:4320`, `GET /rooms` → `200 OK`, JSON body shows
   `rm_101` available and `rm_102` available; response tabs Body/Headers/Trace/Code present;
   History footer records `send GET /rooms 200`.
   Screenshot: `.reports/api-workbench/evidence/endpoints-send-200.png`.
2. **Missing variable** — `GET /rooms?x={{nope}}` → inline error `unresolved variable {{nope}}`
   (not sent), then fixed path sends 200. UI CRUD exercised: New endpoint → Save → Delete with
   inline Confirm; list returns to saved endpoints.
3. **Auth profiles** — dialog lists `Local bearer`, `bearer · secret set`, secret field empty;
   `GET /api/scopes/default/api/auth` returns `secretSet: true` with no `secret` key.
   Screenshot: `.reports/api-workbench/evidence/auth-profiles-dialog.png`.
4. **Auth 401** — clearing auth on `POST /checkInGuest` and sending returns `401 Unauthorized`
   `{"error":"UNAUTHORIZED","message":"Bearer token required"}`; restoring `Local bearer` and
   saving returns 200 on the next valid step.
   Screenshot: `.reports/api-workbench/evidence/auth-401-unauthorized.png`.
5. **Scenario pass** — `Full stay`: GET /rooms → POST /bookStay (captures `reservationId=res_1`) →
   POST /checkInGuest → POST /checkOutGuest. Verdict `PASS 4/4`, `8/8` assertions, 1 capture,
   variables rail updates `reservationId=res_1`; step 2 shows header editor, capture chip
   `reservationId ← res_1`, assertion pills.
   Screenshot: `.reports/api-workbench/evidence/scenarios-full-stay-pass.png`.
6. **Scenario failure** — `Double booking fails`: step 1 books rm_101, step 2 overlapping stay gets
   409; verdict `FAIL 1/4`, step 2 red `failed · 5 ms`, steps 3–4 grey `skipped`, failure callout
   `Failed at step 2: status eq 201 failed: got 409` with body `ROOM_ALREADY_BOOKED`;
   “Open failing step” selects step 2 with red assertion pill `status eq 201 ✕`.
   Screenshot: `.reports/api-workbench/evidence/scenarios-double-booking-fail.png`.
7. **Scenario editing** — New scenario → Add step → set GET /health → Save → Run all gives
   `PASS 1/1` → Delete with inline Confirm removes it. Run step preview works and shows the
   target response (404 RESERVATION_NOT_FOUND when the mock state was reset).
8. **Load healthy (earlier idle run)** — `GET /rooms`, 20,000 virtual users, 64 workers:
   `20,000 / 20,000 simulated users`, 1,282 req/s, p50 30.3 ms, p95 154.2 ms, p99 322.4 ms,
   0 failed, verdict `HEALTHY`. Screenshot: `load-healthy-20k.png`.
9. **Load degraded + verdict** — `/rooms?delay=450`, 200 users, 32 workers: p50 453.6 ms,
   p95 517.2 ms, p99 535.9 ms, verdict `DEGRADED`, advice “Latency rises under load: profile the
   slowest handler step…”. Screenshot: `load-degraded-450ms.png`.
10. **Load validation + host contention** — 6,000,000 virtual users is rejected with
    `virtualUsers is capped at 5000000 per run`; a later 20,000/64 run while another build held
    the shared target directory returned `DEGRADED` p99 1210 ms (381 req/s), demonstrating the
    verdict reacts to real host/server pressure. Screenshot: `load-host-contention-degraded.png`.
11. **History** — rows for LOAD degraded, SCENARIO fail 1/4, SCENARIO pass 4/4, SEND 200.
    Screenshot: `.reports/api-workbench/evidence/history-session.png`.
12. **Persistence/restart** — server stopped and restarted against the same temp DB; all six
    endpoints, two scenarios and the auth profile were still listed and the `Full stay` run
    succeeded again with `PASS 4/4`.
12b. **One million simulated users** — `GET /fast`, 1,000,000 virtual users, 128 workers:
    - API run: 1,000,000 / 1,000,000 completed at 7,561 req/s, p50 14.1 ms, p95 32.5 ms,
      p99 52.2 ms, 0 failed, verdict `HEALTHY` (132 s).
    - UI run: 1,000,000 / 1,000,000 completed at 5,240 req/s, p50 18.6 ms, p95 53.1 ms,
      p99 97.4 ms, 0 failed, verdict `HEALTHY`.
      Screenshot: `.reports/api-workbench/evidence/load-million-healthy.png`.
    - Wrong-method run (`POST /fast` → 404 for every user): 1,000,000 simulated users,
      verdict `UNHEALTHY`, advice to inspect 4xx/5xx and add pooling/timeouts.
      Screenshot: `.reports/api-workbench/evidence/load-million-unhealthy-404.png`.
    - Full server lib suite after the change: `cargo test -p fnscope-server --lib -- --test-threads=1`
      → **566 passed, 0 failed**.
13. **Console/network cleanliness** — fresh tab console error list empty after the final
    send/scenario/load/history flow; all workbench routes under same-origin `/api/scopes/.../api`.

## Film
- Remotion recipe: `Remotions-videos/videos/fnscope-api-workbench/` (script, measured timings from
  8 silent clips, captions, scenes, sources.md, GRILL notes).
- Encode: `videos/fnscope-api-workbench/out/fnscope-api-workbench.mp4` — 36.4 s, 1920×1080, 30 fps,
  10.8 MB; `npm run proof` passed 6/6 with 8 stills viewed.
- Copy for this repo: `.reports/api-workbench/fnscope-api-workbench.mp4`.

## Second slice — assistant power, context, modern UI, motion (2026-12-29, worktree)

Automated gates in `fnscope-worktrees/api-workbench-live-operator`:
- `cargo test -p fnscope-server api_workbench -- --test-threads=1`: **11 passed**
  (3 assistant-tool tests + 8 workbench route/engine tests).
- `cargo test -p fnscope-server workbench_context_is_rendered`: passed after asserting on the rendered body text.
- `node --test ui/scripts/test-lib.mjs`: **249 passed, 0 failed**.
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (288 source files)`.
- `bash scripts/check-modularity.sh`: `MODULARITY_OK: scanned 739 files, 59 debt entries` (debt tightened for AssistantProvider 2171 and LiveOperatorHud 604).
- `bash scripts/check-culture.sh`: `CULTURE_OK`.

Browser lane (fresh Chromium tab on worktree debug build `ui_hash 116fc04fe85f8c2c` against loopback mock 3313, clean console):
- Full-screen shell restored and verified: `[data-api-workbench]` covers the viewport from y=0 with exactly one
  `.api-topbar` (the earlier duplicate-header bug was a `position: relative` override in `.api-shell` CSS that
  broke `fixed inset-0`; removed). Icon-only tab rail (4 × 32px buttons, no text), no embedded AssistantPanel,
  Live Operator HUD above the overlay (z-index 120 > 88).
- Plan-match styling (cream paper, matte amber accent `214 122 30`, hairline borders): top bar brand + scope pill
  with chevron, centered live pill that reads `API running · host` while a scenario runs and `API target · host`
  idle, base URL pill, icon-only auth (badge dot when profiles exist) / Live Operator / theme / close.
  Screenshot: `.reports/api-workbench/evidence/plan-match-endpoints-builder.png`.
- Endpoints builder now carries the scenario workflow strip: `Scenario workflow · <name>` label, one chip per
  step with state colors (done/active/failed/skipped), captured-variable pill, and an icon action that opens the
  scenario (4 chips verified).
- Scenario run: sweep + pulsing step cards during the run (`API running` pill, `data-scenario-running=true`),
  then `PASS 4/4` with 3 stat tiles, 2 `{{reservationId}}` variable pills on collapsed steps 3/4, and the CI
  command block `fnscope scenario run full-stay` with copy icon. Footer dock shows the verdict summary
  `PASS 4/4 · 227 ms` right-aligned. Screenshots: `plan-match-scenario-running.png`, `plan-match-scenario-pass.png`.
- Flat plan chrome: header is a single 48px neutral bar (brand tile, scope pill with chevron, centered green
  `API target · host` / `API running · host` pill with no glow or ping, base URL field pill, borderless
  icon-only auth/Live Operator/theme/close). Workbench tabs moved from the old subbar into an icon-only
  segmented rail at the top of the left sidebar (visible on every tab). Shell background is solid paper
  (`rgb(246,242,234)`) so the app underneath can no longer bleed through. Screenshot: `plan-flat-paper-endpoints.png`.
- Sidebar selection now matches the plan: flush amber 3px stripe at the rail edge with soft raised row
  background (scenario and endpoint rows), not an inset bracket.
- Draggable sidebars: `useResizableColumns` + `ResizeHandle` drive left/right column widths in Endpoints and
  Scenarios (and left rails in Load/History). Verified in browser: left 256→346, right 380→422, widths
  persisted to localStorage (`fnscope.api.columns.left/right`), double-click reset to 256/380, body cursor
  restored on pointerup, center keeps a 420px minimum. Screenshot: `resizable-sidebars-graphite.png`.
- Step cards restyled to the plan: expanded card defaults to a compact preview (body in a soft warm code
  block, capture chip, assertion pills) with editing behind an edit/preview icon toggle (`data-edit-step`,
  `data-step-editor`); newly added steps open in edit mode. Add-step is a dashed box with label + hint.
  Verified preview→edit→preview toggling; run gives PASS 4/4 with 3 chips. Screenshot:
  `plan-step-cards-preview-pass.png`.
- Drag reorder freeze fixed: visual dragging starts one tick after dragstart so React doesn't interrupt the
  browser drag, and window-level `dragend`/`drop`/`blur` listeners clear any lost drag state. Verified:
  dragstart+drop reordered `GET,POST,POST,POST` → `POST,POST,GET,POST` with zero lingering `.api-dragging`;
  dragstart followed by an outside release clears `.api-dragging`/`.api-drop-target` to 0.
- Response panel trace rows connect with a vertical line (`.api-trace::before`).
- Surface reinstall/restart for this slice: not run yet (changes are isolated in this worktree).

## Known gaps (explicit follow-ups, not hidden)
- Scanning routes from existing frameworks and attaching to a user-run server command is not in
  this slice; the browser lane used a loopback mock API and manual endpoints.
- Route/server code generation from API nodes is not in this slice.
- Assistant catalog tools (`api.sendRequest`, `api.runScenario`, `api.loadTest`) are not registered
  yet because catalog/permission/model files are at debt ceilings; the HTTP routes and UI are the
  contract surface now.
- Load workers run as OS threads capped at 256; 5,000,000 virtual users is a request-count cap and
  a duration cap stops long runs early. Reports label simulated users vs in-flight workers honestly.
- Secrets are stored in the local SQLite database and masked from HTTP; OS keyring storage is a
  later hardening step.
ract surface now.
- Load workers run as OS threads capped at 256; 5,000,000 virtual users is a request-count cap and
  a duration cap stops long runs early. Reports label simulated users vs in-flight workers honestly.
- Secrets are stored in the local SQLite database and masked from HTTP; OS keyring storage is a
  later hardening step.

## Third slice - Live Operator visibility, lean context, tool guards

### Slice 1 - HUD reply visibility and workbench-visible drawer (stamp e68c33efc4973e2b)

Browser lane on temp workbench server `4315` (`tests/fixtures/sample_app`, fresh DB, mock LLM
`4399`, `agentRuntime builtin`, `toolModel mock-model`):
- HUD collapsed orb -> expanded composer labelled `API workbench Live Operator`; asked
  `hello operator`; mock replied `Mock assistant reply.`.
- Reply surface persisted longer than the old 6 s timer (waited 7 s): still visible; Dismiss and
  Full assistant controls present, `Thread (2)` toggle present.
- Thread toggle switched to `Latest reply` and rendered `data-live-thread` with `YOU hello operator`
  and `OPERATOR Mock assistant reply.`.
- Full assistant opened `#fnscope-assistant-dock` with `data-open=true`, computed `position: fixed`,
  `z-index: 130`, width 440px, visible at a point inside the workbench overlay (`elementFromPoint`
  is inside the dock); HUD hidden while the drawer is open.
- Collapsed badge `[data-live-reply-badge]` shows `Reply`; clicking reopens the reply surface; Dismiss
  then Collapse removes both reply surface and badge. Thread state and reply survived workbench close.
- Evidence screenshots to be copied to `.reports/api-workbench/evidence/`; console: only an unrelated
  403 from `/api/terminal/sessions/.../output` observed after closing the workbench (no errors during
  the operator flow).

### Slice 2 - Lean live context, selection/drafts, on-demand detail (stamp 58499f2f25b10894)

Browser lane on temp workbench server `4315` (mock LLM records received prompts):
- Unsaved endpoint draft edited in the UI (path `/probe`, name `Draft probe`, body `{"secret":"XXXSECRET"}`),
  dirty indicator present; asked the HUD `What do you see in my workbench?`.
- Prompt captured by the mock (`role=user`) contains the compact live context, 427 characters:
  `API workbench live context (you are in the API workbench; use api.* tools instead of shell curl;
  saved records change live, unsaved drafts need Save): {"open":true,"scope":"Default","tab":"endpoints",
  "baseUrl":"http://127.0.0.1:3000","vars":{},"sel":{"endpointId":null,"dirty":true,
  "draft":{"method":"GET","path":"/probe","bodyChars":22}},"counts":{"endpoints":0,"scenarios":0,"auth":0},
  "endpoints":[],"scenarios":[],"auth":[]}`.
- Full endpoint body (`XXXSECRET`) is NOT in the prompt; the server-side `API workbench saved records`
  duplicate block is absent while live context is present (`has_saved=False`).
- Unit evidence: `cargo test -p fnscope-server workbench` -> 13 passed including
  `live_workbench_context_replaces_saved_workbench_summary`,
  `tools_create_inspect_and_delete_scenario_records` (listWorkbench endpointId/scenarioId filters and
  unknown-record errors); `node --test ui/scripts/test-lib.mjs` -> 251 passed including the bounded
  context/selection-store test (`<= 2400` chars, secrets/bodies excluded, dedup writes).

### Slice 3 - Operator tool guards and runStep (stamp 58499f2f25b10894)

Runtime probe through the real tool bridge on temp server `4315` (`/api/scopes/default/agent/tools/call`):
- `api.upsertScenario` with capture `from: "body"` -> `ok:false`,
  `step 1 capture "reservationId" from must be status, body.<dot.path> (e.g. body.id), or header.<Name> (got "body")`.
- `api.upsertScenario` with status assertion `expected: {}` -> `ok:false`,
  `step 1 status assertion expected must be a number (got {})`.
- Valid 2-step scenario created -> `ok:true`, id returned.
- Creating a second scenario with the same name and no id -> `ok:false`,
  `scenario name "Guard probe" already exists (id sc_...); include that id in scenario.id to update it instead of creating a duplicate`.
- `api.upsertScenario` with the existing id -> `ok:true` (1 step).
- `api.runStep` `{scenarioId, stepIndex: 0, baseUrl: http://127.0.0.1:4399}` ->
  `ok:true`, summary `Guard probe step 1 (GET /health) PASS (0 assertions failed)`, `report.ok:true`,
  step `GET /health done 200`.
- `api.runStep` `stepIndex: 9` -> `ok:false`, `stepIndex 9 out of range (2 steps)`.
- Cleanup `api.deleteScenario` -> ok.
- Rust: `cargo test -p fnscope-server workbench` -> 14 passed (new
  `scenario_tools_validate_captures_assertions_duplicates_and_run_step`); catalog spec list includes
  `api.runStep` and mutating markers include `api_runStep`.
- Full workspace suite (`cargo test --workspace -- --test-threads=1`) after slice 3:
  green, including the updated golden tool manifest (11 api.* tools), CLI compact list
  (summary cap 12 chars keeps 3,000-char budget), CLI guidance budget (tightened copy,
  under 6,800), and Code Mode signature budget (api nested records render as `obj`;
  budget documented 7,000 with actual build description 6,774 chars).
- `cargo fmt --all -- --check`, `cargo test -p fnscope-server workbench` (14 passed),
  `node --test ui/scripts/test-lib.mjs` (251 passed), `node ui/scripts/check-ui.mjs`
  (291 files), `check-culture.sh`, `check-modularity.sh` (742 files, 59 debt entries).

- Final full workspace suite after budget upkeep: `cargo test --workspace -- --test-threads=1`
  green across all crates (fnscope-server 576 passed, fnscope-cli 107 passed, fnscope 82/54/7,
  parser/store/etc all ok). `return_hint` moved to `agent/code_manifest_hints.rs` and the
  code_manifest debt ceiling tightened 790 -> 780 while keeping 743 files / 59 debt entries.

### Critic round and CI repair

Three read-only critics ran on the inherited session model (Behavior & Experience, Metrics &
Efficiency, Reliability & Edge Cases); all three returned FAIL with actionable findings. Fixes
landed in the top branch `fix(api-workbench): harden operator validation, HUD state and context edges`:

- P1 unknown-id scenario/endpoint updates no longer create rows or bypass duplicate guards:
  `api.upsertScenario` rejects an unknown non-empty id (`unknown scenario id ...; omit id to create`),
  `api.upsertEndpoint` rejects unknown endpoint ids; HTTP scenario create rejects duplicate names.
- P1 status assertions must be integer HTTP statuses 100-599 (rejects 200.5, -1, strings, objects).
- P2 names/captures are trimmed before storage and duplicate comparison (`" code "` -> `code`,
  `" fixprobe "` duplicate rejected); HTTP CRUD shares `validate_scenario` from
  `agent/tools/api_workbench_args.rs`.
- P2 plan mode allows `api.listWorkbench` (Policy::plan rule + test); mutating api tools remain denied.
- P2 runStep rejects negative/fractional `stepIndex` with a clear message and rejects passing both
  `stepId` and `stepIndex`; valid stepIndex/stepId still pass.
- P2 HUD fixes: composer placeholder restored to `Tell fnscope what to change\u2026`; typing no longer
  dismisses the reply; sending resets the Thread view; reply persists until explicit Dismiss/collapse
  badge. (Dismissal is still per-session, not persisted across reload; accepted.)
- P2 context bridge fixes: `clearWorkbenchContext` resets selection; `setWorkbenchSelection` ignores
  `undefined`; live context is not published while loading/error so the server saved-summary fallback
  applies; oversized states shrink structurally (array caps/report/load dropped) and stay valid JSON
  (worst-case 2343/2400 chars; unit test parses JSON). 
- Docs drift fixed: PRD-TRD no longer claims an embedded AssistantPanel/single full dump; IMPL no
  longer lists removed `WorkbenchAssistant.tsx` and records the 11 registered `api.*` tools.
- Metrics P2: code_manifest comment aligned (index ~6.1k, full description ~6.8k); HUD net line delta
  recorded (LiveOperatorHud 604->570, new LiveOperatorReply 172, net +139; per-file ratchet kept);
  culture gate lane documented (WSL with GIT_DIR/GIT_WORK_TREE because worktree .git has a Windows path).

CI repair: PR #119/#120/#121 failed Verify because the base layer lacked the budget/golden-manifest
fixes and the stamps in ui/dist/index.html were stale. A base-layer commit
(`fix(ci): keep prompt budgets and tool manifest green with api tools`) now carries the compact CLI
summary cap 12, Code Mode api depth-1 rendering + 7,000 budget/comment, return_hint extraction
(code_manifest 781->780 ceiling 780), golden manifest with the 10/11 api.* names, prompt copy trims,
and plan-mode api.listWorkbench allow. Stack branches were rebased onto it with stamps recomputed from
the tree; PR #122 Verify had already passed before the critic-fix rebase.

Remaining accepted notes: HUD dismissed state not persisted across reload; upsertEndpoint accepts any
method string; UI HUD state transitions are covered by source assertions plus live browser probes
rather than a DOM test harness; full gates run on the top branch (`cargo test --workspace -- --test-threads=1`
green: 576 server/107 cli/bins/parsers, UI 251, check-ui 291, modularity 743 files, culture OK).

## 2026-12-30 - Detached workspace and bounded rail sections

- `parseApiWorkspaceWindow` accepts `?workspace=api&scope=<id>&label=<name>`, rejects missing
  scope/other windows, and falls back to scope id when label is empty; `apiRailScrollEdges`
  reports up/down hints with 1px tolerance.
- Desktop `openApiWorkspaceWindow` reuses/focuses `fnscope-panel-api-workbench` or creates a
  detached 1280×860 (min 900×600) window; browser/creation failure falls back to the in-window
  overlay (`TopBar` keeps the overlay fallback state). The standalone `ApiWorkspaceWindow` renders
  `ApiWorkbench` alone and closes via `closePanelWindow()`.
- Endpoints rail: Routes `max-h-[260px]`, Scenarios `max-h-[150px]`, Variables `max-h-[220px]`;
  Scenarios rail: list `max-h-[260px]`, Variables `max-h-[220px]`; `RailScroll` hides scrollbars
  and overlays animated ChevronUp/Down hints (`motion-reduce:animate-none`).
- Gates: `npm --prefix ui test` → 258 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `bash scripts/check-culture.sh` →
  `CULTURE_OK`; `bash scripts/check-modularity.sh` → `MODULARITY_OK` (782 files, 59 debt entries).

## 2026-12-30 - Load simulation rail restyle

- `LoadTab` source guards grouped Target request / Load profile cards, a 360px default / 300px
  minimum rail, the labelled amber `Run load simulation` button (no icon-only `IconAction`), and
  the centred empty report state.
- Gates: `npm --prefix ui test` → 259 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh` → rebuilt `ui/dist`;
  `bash scripts/check-culture.sh` → `CULTURE_OK`; `bash scripts/check-modularity.sh` →
  `MODULARITY_OK: scanned 782 files, 59 debt entries`.

## 2026-12-30 - Status-bar API workspace trigger and title-bar polish

- `ApiWorkspaceControl` renders the far-right status-bar trigger (`Waypoints` icon + `API
  workspace` text) and portals the overlay fallback; `ProvenanceStrip` renders it after Source
  Control; the top-bar API icon and TopBar overlay state are removed (source/SSR assertions).
- TopBar source guards title-bar groups (`data-titlebar-brand-group`, `data-titlebar-actions`,
  `data-titlebar-tools`, flat `toolbarButton` actions) and the title-bar CSS gradient/hairline.
- Gates: `npm --prefix ui test` → 259 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`;
  `bash scripts/check-modularity.sh` → `MODULARITY_OK` (782 files, 59 debt entries).
