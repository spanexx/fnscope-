# VERIFY — persistent read-only watchers (Phase 4)

Pack: `watcher-orchestration`
Date: 2026-12-19
Worktree branch: `feature/watcher-orchestration` (stacked on `feature/session-tree-watchers`)
GRILL: `docs/features/watcher-orchestration/GRILL-watcher-orchestration.txt`
PRD-TRD: `docs/features/watcher-orchestration/PRD-TRD-watcher-orchestration.md`
Contract: `docs/contract/rust-api.md` §53

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (`TESTS_EXIT:0`; server 336, parser 185, store 93, CLI 67, agent 59, core 50, model 31, enrich 12, doc 7) |
| `npm --prefix ui test` | pass (186 tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (179 source files)` |
| `bash ui/build.sh` | pass |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Store evidence (schema 27)

The store tests cover `watcher_profiles` round-trip, partial update, unknown-id error and
delete; `watcher_scope_state` enablement idempotency with the other fields kept; reset
clearing a populated row and creating a disabled missing one; `open_findings` upsert by
key (reopening), resolve idempotency, open-only newest-first listing with the watcher
filter; and `forget` removing scope state and findings while the global profile
survives.

## Server evidence

`verdicts_rank_errors_and_audit_mode_never_stages` proves the verdict rules:
- a warning yields `nudge` and a staged prompt containing the finding;
- an error yields `halt` regardless of other findings;
- `audit_only` keeps the verdict but stages nothing;
- a clean check yields `complete` with no prompt.

The routes are wired and compile: profiles CRUD, scoped list/enable, run and reset.
`run_manual_check` runs the zero-token checks (empty schema, dangling schema relation,
draft edge to an unknown target, unreviewed graph changes, active annotations), stores
findings, enables the watcher for the project and returns the staged prompt.

## UI evidence

`npm test` bundles `ui/src/assistant/watcher.ts` and covers verdict labels/tones, the
finding summary, staged prompt selection, mode labels and that mutating tools are not in
the read-only default. The AI Settings **Watchers** tab and the assistant supervisor
strip compile in the production bundle (`bash ui/build.sh`).

## Deviations (documented in GRILL)

- The manual check is deterministic in this item. An isolated persistent LLM watcher
  session needs a second engine session per project, which the current
  `assistant_sessions.scope_id UNIQUE` and `engine_sessions` key cannot express without
  the session-binding rework. The LLM wake, presence-aware countdown, auto-continue
  dispatch and multi-watcher veto are the next item (`WATCHERS-PLAN.md`).
- The read-only policy for that wake is plan mode plus limited access.

## Surface delivery

Desktop workflow run `50423566625` on the stack top (`feature/watcher-orchestration`)
completed `success` (all five package jobs; publish skipped). Installed from its
artifacts: WSL CLI (`cargo install`, `/api/health` `ui_hash: 1b3d58185e06e744` on
port 4310), Windows CLI (`scripts/install-windows-cli.sh`, stamp
`1b3d58185e06e744`), and the Tauri NSIS bundle over the per-user install; the
reopened desktop app reports `ui_hash: 1b3d58185e06e744`, `version: 0.19.0`,
`ok: true` on loopback port 62460. `bash scripts/check-surfaces.sh` ->
`SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources
1b3d58185e06e744`. This delivery covers the whole stack (#63 -> #64 -> #66 -> #67).

## Phase 2 evidence (feature/watcher-hardening, 2026-12-25)

- `cargo test -p fnscope-store --lib delete_agent_session_by_owner_is_scoped_to_project_and_owner`
  -> pass (owner and project scoping, idempotent missing row).
- `cargo test -p fnscope-server --lib watcher_ -- --test-threads=1` -> 6 passed:
  - `watcher_wakes_once_after_clean_final_and_findings_survive_reload`: one main turn
    plus one watcher wake after clean final; standing instructions in the system slot;
    human ask resets streak; `watcher:<id>` agent and assistant sessions persisted with
    `complete` message; `GET /api/scopes/{id}/findings?watcher=` filters by watcher;
    a fresh store handle reloads the same open findings.
  - `watchers::tests::watcher_session_owner_is_namespaced_and_trimmed`.
  - `watcher_turn_limit_blocks_automatic_wake_without_calling_model`: no model call at
    cap, `watcher-turn-limit` error finding, streak not incremented.
  - `watcher_blocked_engine_and_missing_model_fail_closed`: OpenCode profile and
    missing backend return `halt` + `watcher-engine-blocked` /
    `watcher-model-unavailable` with no model call and no session.
  - `watcher_malformed_or_failed_turn_halts_and_reset_clears_sessions`: malformed reply
    and provider error halt with typed findings; reset deletes the watcher's assistant
    and agent sessions, clears state and leaves another watcher's session untouched.
  - `watcher_wake_denies_mutating_tools_even_when_named_in_the_allowlist`: a write tool
    attempt under plan/limited/read-only is denied, no file is written, and the turn
    finishes with its verdict.
- `ui` tests (run from a Windows temp copy with the repo's `node_modules`): 196 passed,
  0 failed; `scripts/check-ui.mjs --source` pass; `dist/` rebuilt with stamp
  `fafa8892729c75e4`.
- Contract §53 updated; drift D-74 resolved; PLAN/IMPL updated.

## Watcher sticker + model picker follow-up (2026-12-26)

- The duplicate inline tasks panel above the composer was deleted; `TasksSticker` beside
  the panel is the single tasks surface.
- New `ui/src/assistant/WatcherSticker.tsx` + `WatcherStickerDock.tsx` mount in `App.tsx`
  beside the tasks sticker, outside the assistant drawer. The sticker polls scope watchers
  while mounted, expands to rows with Run check, Stage, countdown Pause/Resume/Cancel/Take
  over, stop notices and finding details, and quiet UI helpers cover summary tone, run
  notices and draft payload clearing. Manual checks refresh the open session tree.
- `WatcherSettings.tsx` now fetches the agent catalog and renders `ModelCombobox` + the
  reasoning `Segmented` control, both defaulting to the assistant model/thinking, with
  `Use assistant model` clearing both overrides. `ModelCombobox` accepts optional
  `ariaLabel`/`placeholder` props for the inherited label.
- `watcherDraftPayload` sends trimmed `model`/`thinking` even when blank; create still
  normalizes them to absent; `PUT /api/watchers/{id}` passes present blanks through to
  `Store::update_watcher_profile`, whose `CASE`/`TRIM` SQL clears them to `NULL` while
  absent fields stay unchanged.
- UI tests: `npm --prefix ui test` -> 212 passed, 0 failed (includes sticker summary/run
  notice and draft clear-payload assertions); `npm --prefix ui run check` ->
  `UI_CHECK_OK (192 source files)`; `bash ui/build.sh` pass; UI source stamp
  `0aa5e85b3d7d28cf`.
- Full workspace: `cargo test --workspace -- --test-threads=1` -> 1046 passed, 0 failed
  (store 99, server 476, parser 185, CLI 107 + 1, agent 75, core 50 + scan 7, enrich 12,
  model 34); `cargo fmt --all -- --check` and `bash scripts/check-culture.sh` pass.
- Store/server tests:
  `cargo test -p fnscope-store --lib watcher_profile_round_trips_and_updates_partially`
  -> pass with the clear-override assertions;
  `cargo test -p fnscope-server --lib watcher_profile_update_sets_and_clears_model_overrides`
  -> pass (set model-a/high, partial update model-b keeps high, empty model/thinking
  clears both to null).
- Surface delivery: Desktop workflow run `51890059838` built Windows jobs successfully
  (`Package Windows CLI`, `Package Windows x64`); WSL CLI reinstalled with
  `cargo install --path crates/fnscope-cli --locked --force --root ~/.local`; Windows CLI
  installed from `cli-windows-x64`; Tauri NSIS bundle installed from
  `desktop-windows-x64` and reopened (pid `24020`, loopback port `51120`). Desktop
  `/api/health` reports `ok: true`, `version: 0.20.0`, `ui_hash: 0aa5e85b3d7d28cf`; a
  live API probe on the desktop server created a temporary watcher with
  `model: probe-model`, `thinking: high`, cleared both with blank PUT fields (both
  returned null), and deleted it, leaving the existing `watch-me` profile untouched.
  `bash scripts/check-surfaces.sh` -> `SURFACES_OK` for browser, WSL CLI, Windows CLI and
  Tauri desktop at UI sources `0aa5e85b3d7d28cf`.

## Phase 4 evidence (feature/watcher-hardening, 2026-12-26)

- Store (`cargo test -p fnscope-store -- --test-threads=1`): 99 passed, 0 failed.
  Schema 29 adds optional `assistant_messages.origin`, `set_assistant_origin` stamps both
  rows of a turn, and v27 migration still reaches schema 29.
- Server (`cargo test -p fnscope-server -- --test-threads=1`): 475 passed, 0 failed.
  - `watcher_auto_continue_dispatches_with_origin_after_countdown`: a clean final main
    turn schedules an auto-continue countdown; on zero it dispatches through the normal
    assistant route and persists `origin: "watcher:<id>"` on the watcher user and
    assistant rows.
  - `watcher_countdown_pauses_on_activity_and_controls_stop_it`: `POST
    /assistant/activity` pauses a presence-aware countdown and records the `activity`
    stop; manual pause/resume, cancel and take over control it; the stop notice is
    returned by `GET /api/scopes/{id}/watchers`.
  - `watcher_halt_vetoes_other_auto_continue_countdowns`: a watcher verdict `halt`
    blocks every auto-continue from the same seal and records `halt` stops.
- Full gates: `cargo fmt --all -- --check`; `cargo test --workspace --
  --test-threads=1` -> 1045 passed, 0 failed (store 99, server 475, parser 185,
  agent 75, CLI 1 + 107, core 50, nodepath 12, runner 34, others 7);
  `npm --prefix ui test` -> 212 passed; `npm --prefix ui run check` ->
  `UI_CHECK_OK (190 source files)`; `bash ui/build.sh` pass.
- UI: `npm --prefix ui test` -> 212 passed, 0 failed (origin normalization/hydration,
  `mergeArchivedTurns`, countdown clock/percent, stop labels/tones, watcher origin labels,
  activity/countdown routes and payloads); `npm --prefix ui run check` and
  `bash ui/build.sh` pass; contract §53 updated; PLAN/IMPL updated; `check-culture.sh`
  `CULTURE_OK`.
- Surface delivery: Desktop workflow run `51885629939` (head `921b1b7`) succeeded. WSL CLI
  reinstalled with `cargo install --path crates/fnscope-cli --locked --force --root
  ~/.local`; Windows CLI installed from `cli-windows-x64`; Tauri NSIS bundle installed
  from `desktop-windows-x64` and reopened (pid `5420`, loopback port `61196`). Desktop
  `/api/health` reports `ok: true`, `version: 0.20.0`, `ui_hash:
  1bde23e03cbefd14`; `POST /api/scopes/project-aa4316ec85a1a5c7/assistant/activity`
  returns `{"ok":true,"paused":0}`. `bash scripts/check-surfaces.sh` ->
  `SURFACES_OK` for browser, WSL CLI, Windows CLI and Tauri desktop at UI sources
  `1bde23e03cbefd14`.

## Phase 5 + Phase 3 Option B evidence (feature/watcher-hardening, 2026-12-26)

- Phase 5 multi-watcher ordering: `watchers_wake_in_deterministic_profile_order`
  seeds two enabled watchers with reversed insertion order and proves the scan follows
  `created_at ASC, id ASC` (first created watcher's turn runs before the second).
- Phase 5 NDJSON parity: `EngineCapabilities.readOnly` (serde `readOnly`) added to the
  manifest protocol; `ExternalTurnInput`/request line carries `readOnly`, `allowedTools`,
  `parentSessionId`, `parentActionId` and watcher-bound `mcpUrl?watcher=<id>`.
  `external_adapter_watcher_requires_read_only_manifest_and_passes_policy` proves a
  compliant manifest runs a watcher with the policy fields and a non-compliant manifest
  (no `readOnly`) is refused with `watcher-engine-blocked` before the adapter spawns;
  external adapter turns in watcher mode pass read-only policy and verify request fields.
  A watcher turn reporting a workspace write is refused (`read_only_violation`) instead
  of accepting its verdict.
- Phase 3 Option B OpenCode isolation:
  `watcher_opencode_config_is_deny_by_default_and_main_still_asks` proves watcher
  sidecar configs use `*: deny`, deny bash/edit/write/patch/task, allow only native reads
  and the non-mutating allowlisted `fnscope_*` tools (never a mutating tool even if listed),
  bind the MCP URL to `?watcher=<id>`, allow only `fnscope_code_run` in Code Mode, and
  leave the main session's `*: allow` + ask-per-mutation config unchanged.
  `watcher_opencode_permission_bridge_denies_bash_even_in_build_mode` proves unexpected
  watcher permission events (bash, webfetch) are rejected immediately via the headless
  watcher policy even in build/full, with no 600 s approval hang.
  `watcher_mcp_query_enforces_read_only_allowlist` proves server-side `?watcher=<id>`
  policy denies a write and allows an allowlisted read independent of the request body.
- Full gates: `cargo fmt --all -- --check` pass; `cargo test --workspace --
  --test-threads=1` -> 1051 passed, 0 failed (store 99, server 481, parser 185,
  CLI 107 + 1, agent 75, core 50, nodepath 7, runner 12, runner-node 34);
  `npm --prefix ui test` -> 212 passed, 0 failed; `npm --prefix ui run check` ->
  `UI_CHECK_OK (192 source files)`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Contract §53, PLAN/PRD-TRD/IMPL/VERIFY updated; D-75 resolved with test trail.

## Phase 7 evidence (Watchers workspace + sticker placement, 2026-12-26)

- UI: `npm --prefix ui test` -> 217 passed, 0 failed. New tests cover watcher sticker
  target priority and transcript badge labels/tones, `watcherEngineChoices` (built-in,
  inherited active, available/disabled/missing engines), `stickerPlacementLayout`
  (inline panel vs edge docked/closed), `fetchWatcherSession`/`sendWatcherChat` payload
  normalization, redirect/URL/body trimming and malformed/compatibility errors, plus
  source contracts for `WatchersDialog`, `WatcherProfileEditor`, `AiSettingsDialog`,
  App/AssistantPanel wiring and both sticker docks.
- UI checks: `npm --prefix ui run check:source` -> `UI_CHECK_OK (194 source files,
  source only)`; `bash ui/build.sh` rebuilt `ui/dist`; `npm --prefix ui run check` ->
  `UI_CHECK_OK (194 source files)`.
- Backend/server test coverage is in place for the session/chat/owner-event contract
  (`watcher_session_chat_is_read_only_unstamped_and_events_resolve_owner` and related
  watcher suites); this slice did not rerun cargo — the orchestrator owns the full
  Rust workspace gates and three-surface rebuild.
- Contract §53, PLAN, IMPL and `sessions/.last-handoff` updated. Drift D-89 remains
  **Open**: `fnscope:open-session` is dispatched/listened to on `window`, so the
  hand-off works in docked/floating surfaces but cannot cross from the main-window
  Watchers dialog into a separate popped-out assistant webview.

## Phase 7 layout follow-up (2026-12-26)

- Bug: the Session and Profile tabpanels used the HTML `hidden` attribute alongside the
  `flex` utility; Tailwind's `[hidden]` preflight rule and `.flex` have equal specificity,
  so the later `.flex` rule won and both panes rendered together, stacking the profile
  editor under the transcript/direct chat.
- Fix: inactive panels now receive the `hidden` utility class instead of `flex`; the
  dialog header is one compact row (`Watchers` + project label) and the detail header no
  longer repeats a truncated last-finding line.
- Checks: `npm --prefix ui test` -> 217 passed, 0 failed (source contract asserts the
  conditional tab classes); `bash ui/build.sh` -> stamp `6e5dabe18e30f854`;
  `npm --prefix ui run check` -> `UI_CHECK_OK (194 source files)`;
  `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Delivery: commit `8fa5022`; Desktop workflow run `51972807773` built Windows CLI and
  Windows desktop artifacts; WSL CLI, Windows CLI and Tauri NSIS bundle installed; desktop
  `/api/health` reports `ui_hash: 6e5dabe18e30f854`; `bash scripts/check-surfaces.sh` ->
  `SURFACES_OK` for browser, WSL CLI, Windows CLI and Tauri desktop.


## Follow-up verification — transcript timestamps + nudge auto-continue (2026-12-26)

- Root causes from the installed-surface report: message timestamps were present in
  `AssistantArchiveMessage.createdAt` but never rendered in the watcher transcript, and
  `wake_watchers_after_final` skipped every non-`continue` verdict even when a `nudge`
  carried `nextPrompt`, so the assistant was never re-engaged.
- Fix checks: `cargo fmt --all -- --check`; focused
  `cargo test -p fnscope-server --lib watcher_auto_continue -- --test-threads=1` ->
  2 passed, 0 failed (`watcher_auto_continue_dispatches_nudge_with_origin_after_countdown`,
  `watcher_auto_continue_dispatches_with_origin_after_countdown`); `npm --prefix ui test`
  -> 217 passed, 0 failed; `bash ui/build.sh` -> stamp `fe07d50fb314fd43`;
  `npm --prefix ui run check` -> `UI_CHECK_OK (194 source files)`;
  `bash scripts/check-culture.sh` -> `CULTURE_OK`.

- Full workspace gate: `cargo fmt --all -- --check`; first full
  `cargo test --workspace -- --test-threads=1` hit two unrelated Node-launcher
  timeouts under concurrent build load (`runner::node::tests::unknown_constructor_key_is_named`
  timed out after 5 s; `agent::tools::workspace::tests::a_stateful_typescript_sequence_runs_live_when_node_supports_stripping`
  reported Windows `node.exe` did not answer `--version`); both passed individually,
  and the full suite then passed with the Linux Node 24 override:
  `FNSCOPE_NODE=<zed-node-24> cargo test --workspace -- --test-threads=1` ->
  1057 passed, 0 failed (store 99, server 485, parser 185, agent 77 + 1, CLI 107 + 1,
  core 50 + 7, enrich 12, model 34).
- Delivery: commit `788da82`; Desktop workflow run `51979630741` built
  `Package Windows CLI` and `Package Windows x64` successfully (the run is marked
  failure because the unrelated macOS Apple Silicon job was cancelled). WSL CLI
  reinstalled (`cargo install --path crates/fnscope-cli --locked --force --root ~/.local`),
  Windows CLI installed from `cli-windows-x64`, Tauri NSIS installed from
  `desktop-windows-x64`; browser server restarted on port `4310` reports
  `ui_hash: fe07d50fb314fd43`; reopened desktop pid `14236` port `55235` reports
  `ok: true`, `version: 0.20.0`, `ui_hash: fe07d50fb314fd43`;
  `bash scripts/check-surfaces.sh` -> `SURFACES_OK` for all four surfaces;
  `bash scripts/check-culture.sh` -> `CULTURE_OK`.


## Repeated watcher prompts + raw tool-trace final replies (2026-12-26)

- Controller evidence: `cargo test -p fnscope-agent raw_instrument` -> 2 passed:
  raw `instrument:` final text is retried with a corrective system turn and a clean answer wins;
  repeated raw traces exhaust retries and seal `error` without persisting or returning the trace.
- History evidence: `cargo test -p fnscope-server --lib raw_instrument` -> pass
  (`raw_instrument_tool_trace_is_never_replayed_in_history`); watcher unit tests
  `cargo test -p fnscope-server --lib watchers::tests::` -> 15 passed, including automatic
  verdict-history filtering, latest auto-prompt extraction, repeated-prompt halt, and
  `clip_excerpt` keeping the opening and conclusion.
- Server integration: `watcher_repeated_auto_prompt_halts_instead_of_continuing` -> pass; two
  identical automatic `nextPrompt` verdicts halt with `watcher-repeated-prompt` and do not dispatch
  a third automatic turn. Existing `watcher_auto_continue` (2 passed), `watcher_wakes_once`
  (1 passed), and `watcher_halt_vetoes` (1 passed) remain green.
- Full gates: `cargo fmt --all -- --check`; `FNSCOPE_NODE=<linux-node-24>
  cargo test --workspace -- --test-threads=1` -> 1065 passed, 0 failed (CLI 107+1, agent 79,
  core 50+7, enrich 12, model 34, parser 185, server 491, store 99);
  `bash scripts/check-culture.sh` -> `CULTURE_OK` (90 drift rows). No UI source changed in this
  slice. Commit `90b17c1` pushed to `feature/watcher-hardening`; Desktop workflow run
  `52001263076` built `cli-windows-x64` and `desktop-windows-x64` successfully (Windows CLI,
  Linux x64 and Windows x64 jobs passed; macOS jobs still running at verification). WSL CLI
  reinstalled at `/home/spanexx/.local/bin/fnscope`; Windows CLI installed from
  `cli-windows-x64`; Tauri NSIS `fnscope_0.20.0_x64-setup.exe` installed over the per-user
  install and reopened (pid `18756`, loopback port `53670`) with Windows `/api/health` reporting
  `ok: true`, `version: 0.20.0`, `ui_hash: fe07d50fb314fd43`; browser server restarted on
  `127.0.0.1:4310` (pid `13804`) reporting the same version and stamp; `bash
  scripts/check-surfaces.sh` -> `SURFACES_OK` for browser, WSL CLI, Windows CLI and Tauri
  desktop at UI sources `fe07d50fb314fd43`.
