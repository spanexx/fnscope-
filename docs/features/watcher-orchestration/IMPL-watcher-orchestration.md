# IMPL — persistent read-only watchers (Phase 4)

Pack: `watcher-orchestration`
Route: feature-pipeline
Worktree: `feature/watcher-orchestration` (stacked on `feature/session-tree-watchers`)
Contract: `docs/contract/rust-api.md` §53

## Modularization delivery note (2026-12-28)

- Server watcher code moved from the 2,315-line `crates/fnscope-server/src/watchers.rs`
  into `crates/fnscope-server/src/watchers/{mod,types,checks,verdict,instructions,
  persistence,context,engine,wake,presence,views,util,tests}.rs`; the public
  `watchers::*` API and all behavior stayed unchanged.
- UI watcher code moved from `ui/src/ai/Watcher*` and `ui/src/assistant/Watcher*`
  into `ui/src/watchers/{index,rules,tools,verdict,presentation,types,draft,
  workspace,useWatcherWorkspace,useWatcherSession,useWatcherProfileEditor}.ts`
  and `ui/src/watchers/{WatchersDialog,WatcherSidebar,WatcherSessionTab,
  WatcherMessage,WatcherFindings,WatcherProfileEditor,WatcherToolsField,
  WatcherSticker,WatcherStickerDock}.tsx`. `ui/src/lib/types.ts` re-exports
  watcher shapes during migration.
- Modularity culture and CI gate: `docs/concepts/modularity.md`,
  `.agents/skills/{blackbox-module-planning,modular-blackbox-coding,
  fnscope-browser-test,recursive-improvement}/SKILL.md`, and
  `scripts/check-modularity.sh` (Verify job + debt ratchet).

## Phase 1a — Store (schema 27) [delegated slice]
- [x] `STORE_SCHEMA_VERSION = 27`; `watcher_profiles`, `watcher_scope_state`, `open_findings`
      with the documented keys, indexes and project cleanup.
- [x] `WatcherProfile`, `WatcherScopeState`, `OpenFinding` types.
- [x] Profile CRUD, scope enable/list/get, findings upsert/list/resolve; present-but-empty
      `model`/`thinking` clears those overrides on update while absent fields stay.
- [x] Tests: profile round-trip and update, scope enable idempotent, findings upsert by key
      and resolve, project cleanup.

## Phase 1b — Server deterministic check [server slice]
- [x] `watchers.rs`: `parse_verdict` (lenient JSON), `run_checks(store, scope, profile) ->
      WatcherRun` covering empty schemas, dangling/inverse schema relations, draft edges to
      unknown targets, recent `ActionFailed` rows, unreviewed graph changes and active
      annotations.
- [x] Routes: profiles CRUD, scoped watcher list/enable, run, reset.
- [x] Run stores findings, updates the scope state `last_finding`, returns
      `{ ok, verdict, rationale, nextPrompt?, findings, sessionId }`.
- [x] Tests: a project with an empty schema and a dangling draft edge yields `halt` with
      both findings; a clean project yields `complete`; findings persist and resolve.

## Phase 1c — UI [delegated: UI slice]
- [x] `ui/src/assistant/watcher.ts` pure helpers (verdict label/tone, finding summary,
      staging text) + tests.
- [x] AI Settings watcher tab: profile list/create/edit/delete, allowed-tool checkboxes
      with mutating tools locked, Reset session.
- [x] Watcher sticker beside the assistant panel (outside the drawer): enabled watchers,
      Run check now, verdict and findings, Stage prompt (fills the composer, never sends).
- [x] Tasks live only in the side tasks sticker; the duplicate inline tasks panel above
      the composer is removed.

## Hardening and Phase 0.6 (feature/watcher-hardening)
- [x] Phase 0.1-0.5 read-only hardening: canonical mutability classifier, MCP route
      permission gate, fail-closed approvals, per-session allowlist + hard read-only,
      Code Mode manifest filtering, contract §32 and drift D-69..D-73/D-78..D-86 closed.
- [x] Phase 0.6 annotation notes (locked decision): `annotation.note` creates open agent
      annotations; `annotation.setStatus` and owner-scoped `annotation.markInProgress`
      move only agent-authored active notes between `open` and `in_progress`; humans keep
      resolve/dismiss; UI labels `Agent note`; contract §49 and drift D-76 resolved.
- [x] Phase 1 schema 28 multi-owner sessions: `assistant_sessions.owner_key`, unique
      `(scope_id, owner_key)`, v27 migration to `main`, owner-aware store APIs, watcher
      reset deletes its owner session; contract §28.1a/§53; drift D-74 narrowed to Phase 2.

## Phase 2 — Built-in LLM wake
- [x] Deterministic `run_checks` first, then one bounded Built-in turn through `agent::run`
      in `plan` mode, `limited` access, hard read-only, profile allowlist (empty ->
      no-tools sentinel), profile engine/model/thinking and standing instructions in the
      ambient system slot.
- [x] Persistent `watcher:<id>` assistant session + mapped `agent_sessions` row; `session_id`
      persisted on scope state; reset deletes both assistant and agent rows.
- [x] Strict/lenient verdict parsing (`continue|nudge|halt|complete`); malformed reply and
      failed turn halt with `watcher-malformed-verdict` / `watcher-turn-failed`; non-builtin
      engine and missing backend fail closed (`watcher-engine-blocked` /
      `watcher-model-unavailable`) with no model call.
- [x] `GET /api/scopes/{id}/findings` with optional `?watcher=`; findings persist across
      reload.
- [x] Automatic wake only after clean `ScopeSealed { reason: "final" }`; never on cancel,
      error, step limit or `session.idle`; `maxConsecutiveTurns` enforced
      (`watcher-turn-limit`, no model spend, no turn counted); human activity resets streak.
- [x] UI: persisted findings loaded/displayed, refreshed after run; `continue` verdict
      shown; Stage enabled only with non-empty `nextPrompt` (`complete`/`audit_only` never
      stage); nothing auto-sends.
- [x] Tests: store `delete_agent_session_by_owner`; server scripted-backend integration
      tests (wake once on final, turn cap, malformed/failed halt, findings persistence,
      read-only/allowlist denial, blocked engine/model, reset clears sessions); UI helper
      and API tests.
- [x] Contract §53 updated; drift D-74 resolved.
- Later phases (not this item): OpenCode isolation (Phase 3), presence-aware countdown,
      auto-continue dispatch (Phase 4), multi-watcher veto and NDJSON parity (Phase 5).

## Phase 4 — presence + auto-continuation (schema 29)
- [x] Store schema 29 adds nullable `assistant_messages.origin`; `AssistantMessage.origin`,
  `AssistantRequest.origin`, `AssistantMessageView.origin` and
  `set_assistant_origin(session_id, seq, origin)` stamp user and assistant rows of one turn.
- [x] `WatcherPresence` in-memory countdowns keyed by `(scope, watcher)`; after a clean
  final seal all verdicts are collected, any `halt` vetoes auto-continue and records
  `halt` stops for the other watchers, otherwise eligible `auto_continue` watchers
  schedule a presence-aware countdown task.
- [x] Countdown task polls presence every 250 ms; pause/resume/cancel/take_over controls
  and `/assistant/activity` pings; when it reaches zero it dispatches through the normal
  assistant route with `origin: "watcher:<id>"`; watcher-origin turns do not reset the
  streak or preempt other countdowns; every stop records a `stop` notice.
- [x] UI polls scope watchers while open, renders countdown bars (Pause/Resume/Cancel/Take
  over), stop notices, Watcher origin badges, sends throttled composer activity pings,
  and reconciles archived watcher turns into live placeholders (`mergeArchivedTurns`).
- [x] Tests: store `assistant_origin_is_optional_and_stamped_per_message` and schema 28->29
  migration; server `watcher_auto_continue_dispatches_with_origin_after_countdown`,
  `watcher_countdown_pauses_on_activity_and_controls_stop_it`,
  `watcher_halt_vetoes_other_auto_continue_countdowns`; UI origin/hydration/merge,
  countdown/stop/origin helpers, API normalization and route tests.
- [x] Contract §53 updated.

## UI follow-up — watcher sticker + model controls (2026-12-26)
- [x] Removed the duplicate tasks panel above the composer; tasks exist only in the side
      tasks sticker.
- [x] Added `WatcherSticker` + `WatcherStickerDock` outside the drawer beside the tasks
      sticker, with live polling, countdown controls, stop notices, findings detail,
      Run check, Stage and Take over; manual checks refresh the open session tree.
- [x] Watcher settings expose a Built-in catalog model picker and reasoning picker, both
      defaulting to the assistant configuration, with "Use assistant model" clearing
      saved overrides; `PUT /api/watchers/{id}` clears blank `model`/`thinking`.
- [x] Manual run notices append the first error finding detail so provider failures are
      visible without weakening the fail-closed halt.
- [x] Tests: store `watcher_profile_round_trips_and_updates_partially`, server
      `watcher_profile_update_sets_and_clears_model_overrides`, UI watcher sticker/run
      notice/draft payload tests.
- [x] Contract §53 and PLAN/PRD-TRD/VERIFY updated.

## Phase 5 — multi-watcher + external NDJSON parity (2026-12-26)
- [x] `EngineCapabilities.readOnly` on the manifest (`readOnly`), true for Built-in and
      OpenCode, opt-in for external adapters.
- [x] `ExternalTurnInput`/request line adds `readOnly`, `allowedTools`,
      `parentSessionId`, `parentActionId`; watcher turns bind `mcpUrl` to
      `?watcher=<id>`.
- [x] `WatcherWakeDeps` carries `WatcherEngine` (Built-in / External / OpenCode) and
      registers the real engine id on `agent_sessions`; non-compliant adapters fail
      closed before spawn; watcher writes are refused.
- [x] `?watcher=<id>` on MCP/tools routes forces plan/limited, hard read-only,
      allowlist and the watcher session server-side.
- [x] Multi-watcher order pinned by `created_at ASC, id ASC` and tested; halt vetoes
      all auto-continues from the same seal.
- [x] Tests: deterministic order, external request policy, non-compliant refusal,
      watcher MCP allowlist/read-only.

## Phase 3 Option B — isolated OpenCode watchers (2026-12-26)
- [x] Per-watcher sidecar/temp/tracer keyed by `watcher_scope_key`; generated config
      is deny-by-default (`*: deny`; native reads allowed; mutation tools denied; only
      non-mutating allowlisted `fnscope_*` or `fnscope_code_run` in Code Mode) and its
      MCP URL carries `?watcher=<id>`. Main-session config stays `*: allow` with asks.
- [x] Watcher OpenCode turns never use CLI tool mode; unexpected permission events use
      a headless `ServerPermission` with the watcher read-only + allowlist policy so
      they reject immediately (no 600 s approval hang).
- [x] Tests: `watcher_opencode_config_is_deny_by_default_and_main_still_asks`,
      `watcher_opencode_permission_bridge_denies_bash_even_in_build_mode`; D-75
      resolved; contract §53 updated.

## Phase 7 — Watchers management dialog + sticker placement (2026-12-26)
- [x] Backend: `WatcherTrigger::HumanChat`, shared bounded read-only turn path for
      `wake_watcher`/`chat_watcher`, unstamped human chat vs `watcher:<id>` wake origin,
      failed/success status on the mapped `agent_sessions` row, chat resets streak and
      preempts that watcher's countdown without verdict/findings/scope-state writes.
- [x] Routes: `GET .../watchers/{id}/session` camelCase `{watcherId, session, messages,
      agentSession}` (empty/null before first turn, unknown watcher 404);
      `POST .../watchers/{id}/chat` `{message}` returns refreshed session + `{ok:true}`;
      `scoped_agent_session_events` resolves owner (`main`/`watcher:<id>`/`subagent:<id>`).
- [x] UI API/types: `WatcherSessionResponse`, `WatcherChatResponse`,
      `fetchWatcherSession`, `sendWatcherChat`; shared normalizer with assistant/archive
      validation and compatibility-mode handling.
- [x] Extracted `ui/src/ai/WatcherProfileEditor.tsx` with all runtime engine choices,
      inherited active-engine default, model/reasoning, schedule/tools/instructions and no
      stale D-75 non-built-in gating.
- [x] Added `ui/src/ai/WatchersDialog.tsx` workspace modal (profile rail, New watcher,
      enable, Run check now, Reset session, Open in assistant, countdown controls,
      Session/Profile tabs kept mounted, findings/staged prompt, read-only transcript,
      direct chat composer, polling and `fnscope:watcher-run` refresh).
- [x] Layout follow-up: inactive Session/Profile panels add the `hidden` utility class
      because Tailwind's `.flex` overrode the HTML `hidden` attribute, which had shown the
      profile editor below the session/chat; compacted the dialog header and removed the
      duplicated last-finding subtitle from the detail header.
- [x] AI Settings → Watchers shortcuts to the dialog (`onOpenWatchers`, fallback button);
      removed `WatcherSettings.tsx`.
- [x] Compact `WatcherSticker` + `WatcherStickerDock` target-selecting click-through tab;
      compact inline/edge sticker layout shared by `TasksSticker` and both docks; App and
      `AssistantPanel` inline `stickers` wiring plus `fnscope:open-session`.
- [x] Tests: UI helpers/API/source contract in `ui/scripts/test-lib.mjs`; server session/
      chat/owner-event coverage (`watcher_session_chat_is_read_only_unstamped_and_events_resolve_owner`).
- [x] Docs: contract §53, PLAN, IMPL, VERIFY; drift D-89 records the unresolved cross-window
      `fnscope:open-session` hand-off when the assistant is popped out.
- [ ] Orchestrator gates pending: full Rust workspace tests/fmt, culture, three-surface
      rebuild and `scripts/check-surfaces.sh` (UI tests/check/build already green).

## Follow-up — repeated auto prompts + raw tool-trace final replies (2026-12-26)
- [x] Controller rejects final replies containing raw `instrument:` tool syntax, retries at most
      twice with a corrective system turn, discards raw prose from tool-call steps, and seals
      `error` without persisting the raw trace after retries are spent.
- [x] `assistant_memory` hot-window and recall selection drop assistant rows that look like raw
      `instrument:` tool traces so polluted history cannot be replayed.
- [x] Watcher automatic wakes exclude the watcher's own earlier automatic verdict turns from model
      history (human chat stays), read the latest assistant excerpt with head and conclusion,
      and halt with `watcher-repeated-prompt` when the same automatic `nextPrompt` repeats.
- [x] Tests: controller raw-trace retry/exhaustion, history raw-trace filtering, watcher history
      filtering/previous-prompt/repeat-halt/context excerpt, and server integration
      `watcher_repeated_auto_prompt_halts_instead_of_continuing`.
- [x] Contract §37/§53 updated.

## Gates
- [x] fmt, workspace tests, UI tests/check/build, culture, VERIFY, ledger, PR.
- [x] Phase 4 gates re-run on 2026-12-26: `cargo fmt --all -- --check`, `cargo test
      --workspace -- --test-threads=1` (1045 passed, 0 failed), `npm --prefix ui test`
      (212 passed), `npm --prefix ui run check` (`UI_CHECK_OK (190 source files)`),
      `bash ui/build.sh`, `bash scripts/check-culture.sh` (`CULTURE_OK`).


## Follow-up — transcript timestamps + nudge auto-continue (2026-12-26)
- [x] Transcript rows in `WatchersDialog.tsx` render `message.createdAt` with
      `formatGeneratedAt` inside a `<time dateTime=...>` label beside the message ref, so
      each assistant/watcher turn shows when it ran; source contract added in
      `ui/scripts/test-lib.mjs`.
- [x] `wake_watchers_after_final` in `crates/fnscope-server/src/lib.rs` now vetoes only
      `verdict == "halt"` and schedules any non-halt verdict (`continue`, `nudge`) for
      `auto_continue` profiles with a non-empty `nextPrompt` and remaining streak, matching
      contract §53; test `watcher_auto_continue_dispatches_nudge_with_origin_after_countdown`.
- [x] Drift D-90 resolved and documented with the focused test trail.
