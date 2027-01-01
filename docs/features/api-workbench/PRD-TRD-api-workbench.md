# PRD-TRD — API workbench

## Problem
fnscope can invoke one scanned function, but it cannot exercise an HTTP API:
no saved requests, no chained workflow with captured variables, no auth injection,
and no way to answer "how does the server behave when many users hit it?".

## Goals (this slice)
- Save/list/update/delete HTTP endpoints per scope (GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS).
- Send a request and inspect status, timing, headers, body and response JSON.
- Save scenarios with ordered steps, `{{variable}}` substitution, captures, assertions.
- Run a scenario sequentially with per-step pass/fail/skipped states and a report.
- Manage write-only auth profiles (bearer, basic, API key header/query).
- Run a virtual-user load simulation and report throughput, latency percentiles,
  failures, status counts and a plain-English verdict/advice.
- Persist everything in the local SQLite store keyed by canonical project root.
- Keep the existing workspace intact: workbench opens as a detached native window on desktop
  (the browser lane keeps the full-screen overlay fallback).

## Non-goals (this slice)
- Scanning routes from existing frameworks or starting user-owned servers.
- Generating route/server source files.
- OAuth2 flows, arbitrary pre-request scripting, GraphQL/gRPC/WebSocket.

## Data model (additive, store schema 33)
- `api_endpoints(id, project_root, name, method, path, headers_json, body, auth_profile_id, description, created_at, updated_at)`
- `api_scenarios(id, project_root, name, description, steps_json, created_at, updated_at)`
- `api_auth_profiles(id, project_root, name, kind, header, query_param, secret, created_at, updated_at)`
- Public types live in `fnscope-store::api_workbench_types`; `FnGraph` stays 1.0.0.

## HTTP routes (all scoped under `/api/scopes/{id}/api`)
| Method | Route | Purpose |
| --- | --- | --- |
| GET/POST | `/endpoints` | list / create saved endpoint |
| PUT/DELETE | `/endpoints/{endpoint_id}` | update / delete endpoint |
| GET/POST | `/scenarios` | list / create scenario |
| PUT/DELETE | `/scenarios/{scenario_id}` | update / delete scenario |
| POST | `/scenarios/{scenario_id}/run` | run scenario (`baseUrl`, `variables`, `stopOnFailure`) |
| GET/POST | `/auth` | list masked profiles / create profile |
| PUT/DELETE | `/auth/{profile_id}` | update (omitted secret keeps old) / delete |
| POST | `/send` | send one inline or saved request |
| POST | `/load` | run bounded virtual-user load simulation |
| GET | `/api/api-workbench/capabilities` | feature/method/limit discovery |

Limits: virtual users 1..=5,000,000, concurrency 1..=256, duration <= 300,000 ms,
ramp <= 60,000 ms; response bodies truncated at 256 KiB; request timeout 15 s
(load worker 10 s).

## Behaviour rules
- Variable syntax `{{name}}`; missing variables fail the request with a 400 message
  (`unresolved variable {{nope}}`) instead of sending literal braces.
- `baseUrl` is auto-injected into variables; absolute `http(s)://` paths bypass it.
- Auth: bearer -> `Authorization: Bearer`; basic -> base64 of `user:password`;
  API key -> chosen header (default `X-API-Key`) or `?param=` when query param set.
- Secret values are never serialized back: `GET /auth` and save responses carry
  `secretSet` only.
- Scenario step is `done` when transport ok and assertions pass (and, when no
  assertions exist, status < 400). A failed step stops the run by default; remaining
  steps are `skipped`.
- Captures use `body.<dot.path>`, `header.<name>` or `status`.
- Assertions use `status` | `body` | `header` and `eq` | `ne` | `contains` | `exists`
  | `gt` | `lt` | `lte`; dot paths support array indexes (`rooms.0.status`).
- Load verdict: `unstable` on transport errors/no completions, `unhealthy` if >2%
  failed, `degraded` if p99 > 1000 ms or p95 > 400 ms, else `healthy`.

## UI
Detached API workspace window on desktop (`fnscope-panel-api-workbench`, `?workspace=api`), with
the full-screen overlay (`[data-api-workbench]`) retained as the browser-lane fallback. Tabs:
Endpoints, Load, Scenarios, History.
- Endpoints: rail with filter, endpoint rows (method badge, path, auth lock),
  scenarios shortcut list, editable variables; centre builder (method, path, save,
  delete, send, name/description, Params/Auth/Headers/Body/Tests tabs); right
  response panel (status pill, time, size, Body/Headers/Trace/Code tabs).
- Scenarios: rail with scenario rows and pass/fail marks; header name/description +
  Save / Run all / Run step / Reset / Delete; numbered step cards with inline request,
  headers, captures, assertions, report pills, error box; right report panel
  (PASS/FAIL, request/assertion/capture tiles, per-step rows, failure callout,
  Variables and Curl tabs).
- Load: target picker + editable request, virtual users, workers, duration cap, ramp,
  run button; report panel with verdict, tiles, status chips, time buckets chart, advice.
- History: session send/scenario/load rows with result, duration and time.
- Auth dialog: profile list (`secretSet`), kind, header/query, write-only secret
  input, save/delete with inline confirm.
- Base URL and variables persist per scope in localStorage.

### Load simulation rail styling (2026-12-30)

- The Load rail keeps the shared column width but enforces a `300px` minimum and `360px` default
  so labels and numeric fields never crush against the edge.
- Controls are grouped in labelled cards: a header card with Local pill and guidance, a Target
  request card (saved endpoint, method/path, JSON body), a Load profile card (virtual users,
  in-flight workers, duration cap, ramp-up with icons), a target summary card with status dot,
  and a dashed honest-labelling callout.
- The primary action is a full-width amber button labelled `Run load simulation` (spinner +
  `Running load simulation…` while busy), and the report pane shows a centred icon/title empty
  state instead of a bare hint.

### Detached workspace and bounded rail sections (2026-12-30)

- On the desktop shell the API workbench opens as a detached native window
  (`fnscope-panel-api-workbench`; URL `?workspace=api&scope=<id>&label=<name>`; 1280×860,
  min 900×600) and focuses the existing window if already open; the browser lane keeps the
  full-screen overlay fallback. The detached window renders only `ApiWorkbench` and closes
  through native window close.
- The API workspace trigger lives at the far right of the bottom status bar
  (`[data-api-workbench-trigger]`, `Waypoints` icon + `API workspace` text — the only status-bar
  control with a visible label besides invoke mode, to promote the workspace); the top-bar API
  icon is removed. `ApiWorkspaceControl` owns the trigger + browser overlay portal so the main
  App stays lean.
- The Endpoints rail bounds Routes (`max-h-[260px]`), Scenarios (`max-h-[150px]`) and Variables
  (`max-h-[220px]`); the Scenarios rail bounds the scenario list (`max-h-[260px]`) and Variables
  (`max-h-[220px]`). Each bounded section uses `RailScroll` with hidden scrollbars and short
  animated up/down chevrons while more rows exist in that direction, so Scenarios and Variables
  stay visible below long route lists.

## Assistant power and live context (2026-12-29 addendum)

Assistant tools (catalog `api.*`, registered in `build_registry_with_code`):
- `api.listWorkbench` — endpoints, scenarios, masked auth profiles, limits.
- `api.upsertEndpoint`, `api.deleteEndpoint`.
- `api.upsertScenario`, `api.deleteScenario`.
- `api.upsertAuth` (omitted secret keeps stored secret), `api.deleteAuth`.
- `api.sendRequest` — saved endpoint or inline request + baseUrl/variables.
- `api.runScenario` — saved scenario id/name + baseUrl/variables/stopOnFailure.
- `api.loadTest` — request + virtualUsers/concurrency/durationMs/rampMs.
Mutating tools are classified through `tool_is_mutating` (full access executes;
limited asks; plan denies), and every handler calls the same engine/store methods
as the HTTP routes.

Assistant context (third-slice update):
- `AssistantRequest.workbenchContext` carries a compact bounded live index (<= 2400
  chars: tab, baseUrl, variables, endpoint/scenario index lines, selection + dirty
  draft summary, active scenario verdict) while the workbench is mounted; full
  bodies/assertions stay on demand via `api.listWorkbench({endpointId|scenarioId})`.
- `assistant_context/workbench.rs` adds saved workbench records from the store
  (method/path/name for endpoints, scenarios + steps, masked auth names) only when
  no live workbench context is present, so the prompt never carries both.
- No embedded AssistantPanel exists in the workbench (superseded by the third
  slice): the Live Operator HUD is the only operator surface there; its "Full
  assistant" action opens the docked drawer fixed above the workbench overlay
  (`html[data-api-workbench]`, z-130 > overlay z-88).
- While the workbench is open, records poll every 2.5 s by fingerprint and refresh
  when the assistant created or changed them.

Workbench UX addendum:
- Steps: drag handle (HTML5 DnD), move up/down icon buttons, expand/minimize
  toggle (clicking the selected expanded step collapses it; `Minimize` chevron
  also collapses), collapsed cards retain the report status chips.
- Right panel tabs: `Report | Response | Variables | Curl`. `Response` shows the
  last single-step run outcome, or the selected step's response from the last
  scenario report; the inline step preview under the list was removed.
- Scenario running animation: top indeterminate sweep track, staggered card
  pulse while running, result enter/pop animations, animated verdict pill; a
  minimum 420 ms run-all / 320 ms run-step visibility window; honours
  `prefers-reduced-motion`.
- Visual language: rounded glass cards, compact segmented icon-only tab bar,
  icon-only action buttons with aria-label/title tooltips, modern focus rings
  and hover lift; all existing `data-*` hooks preserved.

## Constraints / invariants
- New source files stay under the 450-line modularity cap.
- No absolute paths in code or docs.
- HTTP response shapes additive; existing routes unchanged.
- Browser CSP unchanged (server-side HTTP execution).

## Third slice - Live Operator visibility, lean context, tool guards (2026-12-29)

HUD reply visibility (slice 1):
- `LiveOperatorHud.tsx` keeps the 44px orb; completed replies no longer auto-dismiss
  after 6 s. Expanded HUD renders `HudReplySurface` from `LiveOperatorReply.tsx`:
  latest reply text, action/consent chips, Thread toggle (last 6 non-empty turns),
  Full assistant link and explicit Dismiss.
- Collapsed HUD shows a subtle `Reply` badge (`data-live-reply-badge`) when the
  latest assistant reply is undismissed; clicking opens the reply card.
- `ApiWorkbench` marks `document.documentElement.dataset.apiWorkbench = 'true'`;
  scoped CSS lifts `.ws-assistant-dock[data-open='true']` to fixed z-130 above
  the workbench overlay (z-88) so the full assistant opened from the HUD is usable.

Lean workbench context (slice 2):
- `buildWorkbenchContext` emits a bounded compact index (<= 2400 chars): mode
  sentence, activeTab/baseUrl/variables, one-line endpoints and scenarios,
  masked auth, active selection (endpoint/scenario/step), dirty/draft summary,
  and only the active scenario verdict. Full detail is on demand via
  `api.listWorkbench({ endpointId?, scenarioId? })`.
- `assistant_context/assemble.rs` skips the server `saved_summary` block when live
  workbench context is present (no duplicate records).

Operator tool guards (slice 3):
- `api.upsertScenario` documents and validates capture `from` (`status`,
  `body.<dot.path>`, `header.<Name>`), requires numeric expected for `status`
  assertions, rejects non-httpStatus expected values, and rejects creating a
  duplicate scenario name without an id (error names the existing id).
- `api.runStep` runs one scenario step (`scenarioId`, `stepId` or `stepIndex`,
  baseUrl/variables) and returns the step report; registered as mutating.

## Detached API window status bar and shortcut (2027-01-01)

- The detached API workspace window renders the shared minimal `DetachedWindowStatusBar` at the
  bottom (Local-only/workspace identity, last request/verdict via `WorkbenchStatusDetail`, and
  switcher tabs for other open detached windows excluding itself). The browser overlay uses the
  same bar without switcher tabs. The old bespoke API footer is replaced.
- `ApiWorkspaceControl` and `WorkbenchHeader` show platform shortcut hints:
  `Mod+Shift+W` opens/focuses the API workspace (detached window or overlay fallback), and
  `Mod+Shift+H`/`Mod+Shift+T` toggle Live Operator/theme. The API workspace trigger keeps its
  far-right status-bar position and `data-api-workbench-trigger` marker.
- Opening/focusing the detached API window calls `noteDetachedWindowOpened`; closing it emits
  `fnscope-panel-closed` with `api-workbench` and clears switcher tabs everywhere. Native menu
  ids `open-api-workspace` and `toggle-theme` are registered in the shared 26-id contract.
