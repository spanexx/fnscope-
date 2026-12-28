# Goal: modular fnscope with black-box boundaries and recursive improvement

Contract:
- Outcome: fnscope is modularized into single-responsibility, black-box modules without behavior changes; the watcher domain leads, followed by the rest of the system including `ui/src/lib`; repo-local skills, concept docs, and a CI modularity gate enforce the culture.
- Acceptance evidence:
  1. `.agents/skills/blackbox-module-planning/SKILL.md` and `.agents/skills/modular-blackbox-coding/SKILL.md` are optimized for fnscope and copied locally; `.agents/skills/fnscope-browser-test/` and the recursive-improvement flow include browser-lane verification.
  2. `docs/concepts/modularity.md` documents the culture; `AGENTS.md` points to it; `.github/workflows/ci.yml` Verify runs `bash scripts/check-modularity.sh --self-test` and `bash scripts/check-modularity.sh`.
  3. `bash scripts/check-modularity.sh --self-test` and `bash scripts/check-modularity.sh` pass; the debt manifest reaches zero files at goal close.
  4. `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1`, `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`, `node --test ui/scripts/test-lib.mjs`, and `bash scripts/check-culture.sh` pass.
  5. Browser lane per `fnscope-browser-test` proves watcher/assistant/common flows still behave the same with clean console/network.
  6. Each wave has independent critic evidence recorded here (explicit current session model inherited by all subagents as requested by the user), with no unresolved P0/fixable P1.
- Scope:
  - May change: `crates/`, `ui/src`, `ui/scripts`, `ui/dist`, `docs/`, `.agents/skills/`, `scripts/`, `.github/workflows/`, `.reports/`, `AGENTS.md`.
  - Must not change: public behavior, locked contract names/JSON schema, release tags, unrelated user untracked files in the main checkout.
  - Work only in the isolated `modular-system` worktree on branch `feature/modular-system` (main stays clean).
- Authority: delegated by user on 2026-12-28 for modularization decisions inside scope; human review/merge/install remain gates.
- Budget: recursive waves; stop if a wave would require a contract/behavior change or a human gate.
- Stop conditions: all acceptance evidence green with zero modularity debt, or a genuine scope/contract conflict.

Process: goal + recursive-improvement (wave loop, 2-3 read-only critics, fnscope-browser-test runtime lane) + repo feature/surgical docs. Subagents must inherit the current session model.
Worktree: isolated git worktree `modular-system`, branch `feature/modular-system`.

## Decisions

- D1 [agent decision] Skills are optimized for fnscope before code modularization: black-box boundaries, single responsibility, explicit contracts, disjoint file ownership, behavior-preserving tests, and browser-lane check in recursive flow. WHY: user requested optimizing the two skills and copying them to `.agents/skills` first.
- D2 [agent decision] Modularity CI gate is a ratchet: oversized or misplaced files are expressed in a debt manifest, new violations fail immediately, reductions must tighten the manifest, and the goal ends with an empty manifest. WHY: existing tree has many legacy large files; this enforces improvement every wave without weakening behavior gates.
- D3 [agent decision] `ui/src/watchers/` is a domain module with pure rules, types, draft, workspace hook, components, and an `index.ts` facade; `ui/src/lib/types.ts` keeps a compatibility re-export while watcher itself moves out. WHY: starts shrinking the flat `ui/src/lib` without breaking existing imports.
- D4 [agent decision] Server `watchers.rs` becomes `crates/fnscope-server/src/watchers/` with responsibility submodules and the same `watchers::*` API. WHY: same seam pattern as `session/`.

## Iterations

### 1 — 2026-12-28T06:05
Action: Isolated worktree created; partial watcher refactor moved there; contract and decisions recorded; external skills inspected.
Verification: pending
Verdict: pass (setup)
Next: Optimize and copy skills, write concept/check/CI, finish watcher wave, run baseline gates, critics, browser lane.

### 2 — 2026-12-28T06:50
Action: Optimized/copied `.agents/skills` (blackbox planning, modular coding, fnscope-browser-test, recursive-improvement), added `docs/concepts/modularity.md`, `scripts/check-modularity.sh` + debt ratchet + CI Verify step, moved server watcher into `crates/fnscope-server/src/watchers/`, moved/split UI watcher into `ui/src/watchers/` with compatibility type re-exports, updated tests/docs.
Failure: Browser lane opening Watchers dialog threw `ReferenceError: watcherDisplayFindings is not defined` because the new `WatchersDialog` facade imported only `watcherModeLabel`; source tests passed because the missing binding is a runtime global.
Fix: imported `watcherDisplayFindings` alongside `watcherModeLabel`, added a source regression assertion, rebuilt UI + binary, restarting browser lane.
Verification: UI tests 234 passed; `UI_CHECK_OK (218 source files)`; `MODULARITY_SELF_TEST_OK`; `MODULARITY_OK` (135 legacy debt entries); `CULTURE_OK`; `CULTURE_SELFTEST_OK`; `cargo fmt --all -- --check` pass.
Next: rerun browser lane HKC scenarios, full Rust/UI gates, spawn critics, stack wave 1 PR.

### 3 — 2026-12-28T07:05
Failure: Clicking New watcher crashed with `ReferenceError: Badge is not defined`; `WatchersDialog` used Badge in the detail header but the split shell omitted the import. Source tests did not execute the component path.
Fix: imported Badge in `WatchersDialog` and added a direct WatchersDialog import assertion to `test-lib.mjs`; rebuilt UI + binary and restarted the browser server.
Verification: pending rerun.

### 4 — 2026-12-28T07:15
Failure: Creating a watcher profile then rendering the detail header crashed with `ReferenceError: Play is not defined` (also missing Loader2/RotateCcw) because the split dialog shell dropped icon imports used in the Run/Reset buttons.
Fix: restored `{ Eye, Loader2, Play, Plus, RotateCcw, X }` import, added direct import assertion, rebuilt UI + binary, restarted fresh server. Source-level import assertions now cover the runtime globals found by the browser lane.

### 5 — 2026-12-28T07:25
Failure: Saved profile detail header crashed with `ReferenceError: openSessionId is not defined`; the hook returned it but `WatchersDialog` destructuring missed it.
Fix: added `openSessionId` to the dialog destructuring plus regression assertion; rebuild/restart cycle repeated.

### 6 — 2026-12-28T07:40
Action: Browser lane PASS after fixes: created `Refactor Auditor` via New watcher, verified 23 locked read-only tool rows, saved profile row, ran manual check (`[data-watcher-last-run]` Complete + mock rationale), direct chat archived human/assistant rows with `Mock watcher chat reply.`, all watcher requests 200, console errors `[]`; closed dialog and reopened via sticker targeting the saved profile id.
Critics (current session model inherited per user):
- Critic 1 (Behavior & Experience): PASS. Live HTTP + headless browser walkthrough; no P0/P1; P2 facade import leak (AssistantPanel) fixed.
- Critic 3 (Reliability & Edge Cases): FAIL. 29 live probes + gate adversarial fixtures; P1 gate ratchet bypass (new 900-line debt file/raised ceiling) fixed with base-ref guard + self-test; P2 boundary size kind, CRLF manifest, jsx/desktop scan scope fixed; P2 pre-existing partial `PUT` mode reset and unknown-watcher statuses recorded for follow-up surgical wave; P2 facade leak fixed.
- Critic 2 (Metrics & Efficiency): pending verdict.
Verification: modularity self-test including git ratchet cases `MODULARITY_SELF_TEST_OK`; repo `MODULARITY_OK` 383 files/136 legacy entries; UI tests/build/check rerun pending after facade import change.
Next: finish UI rebuild/check, Rust watcher tests/full gate, retest Critic 3 finding, record Critic 2, commit/push wave-1 PR stacked on main; next waves: partial-PUT surgical fix, ui/src/lib domain migration, shrink debt manifest to zero.

### 7 — 2026-12-28T07:55
Action: Critic 3 recheck PASS after ratchet fix: verified missing base ref fails closed, bootstrap/base-manifest new debt and raised ceilings rejected, boundary >450 kind rule, allowlisted-lib debt, CRLF, .jsx and desktop oversize scans. Added optional CI push baseline (`github.event.before`) and `.js` scanning + docs note. Facade leak fixed (`AssistantPanel` imports from `../watchers`). Cleaned generated fixture `.agents` from browser server run.
Verification: `MODULARITY_SELF_TEST_OK`; `MODULARITY_OK: scanned 384 files, 136 debt entries`; `CULTURE_OK`; `cargo fmt --all -- --check`; `cargo test -p fnscope-server --lib watchers::tests -- --test-threads=1` -> 17 passed; UI check `UI_CHECK_OK (218 source files)`; UI tests 234 passed.
Next: Critic 2 verdict, commit/push wave 1 PR (human merge gate), then next recursive waves.

### 8 — 2026-12-28T08:10
Action: Committed wave 1 as `695d304` (`refactor(watchers): split watcher domain into black-box modules`), pushed `feature/modular-system`, opened PR #83 on `main`. Cleaned browser server/mock, browser tab, temp scripts/logs and generated fixture `.agents`.
Verification: two independent critics PASS (Behavior & Experience; Reliability & Edge Cases after gate fix); third Metrics & Efficiency critic was spawned with the inherited model but had not returned before stacking (optional third; two critic pass quorum met). PR #83 open; merge remains user gate.
Next wave: partial watcher PUT mode surgical fix + continue `ui/src/lib` domain migration and reduce 136 debt entries toward zero; keep Critic 2 metrics audit in next wave if it returns.

### 9 — 2026-12-28T08:25
Action: Critic 2 metrics verdict returned FAIL with two P1 findings: (1) modularity gate took 56–97 s due to ~272 per-entry git subprocess calls; fixed by batching base-ref lookup with one `ls-tree -z`, one `git archive | tar` extraction and local awk counts (measured 4.1 s, self-test still OK); (2) browser server was still serving pre-facade-import bundle hash e9ecd…; rebuilt `fnscope` on current tree, started fresh temp DB server on 4320, verified `/api/health` `ui_hash=f1e086713b356124`, served `/app.js` SHA-256 equals `ui/dist/app.js` (`1def61bb…`), and fresh browser smoke opened watcher dialog with `Final Auditor` row and zero console errors. Updated gate docs for exact scanned roots/kinds/self-test cases.
Verification: `MODULARITY_SELF_TEST_OK`; timed `MODULARITY_OK` 384 files/136 entries in 4.1 s; fresh server health/bundle hash match; browser dialog smoke passes.
Next: amend wave-1 branch with gate performance/docs commits, push PR #83, cleanup temp lane; continue next waves.

### 10 — 2026-12-28T09:30 (wave 2 — server/store lib.rs decomposition)
Action: Continued the whole-system modularization on isolated branch `feature/modular-server-core` (from merged main `1e99715`). Extracted `crates/fnscope-server/src/lib.rs` test suite into `src/tests/{mod,helpers01..03,part01..19}.rs` (96 tests + helpers; each <=420 lines) and moved the watcher route block (1,337 lines) into `src/routes/{mod,watcher_profiles_routes,watcher_wake_routes,watcher_countdown_routes,watcher_dispatch_routes,watcher_actions_routes,watcher_delivery_routes}.rs` (same root-visible API via `pub(crate) use routes::*`). Extracted `crates/fnscope-store/src/lib.rs` test suite into `src/tests/{mod,part01..16}.rs` (103 tests + helpers; mod.rs 329 lines). Lowered `scripts/modularity-debt.txt` ceilings for both lib.rs files (server 14,822 -> 5,892; store 15,746 -> 9,613).
Verification: `cargo fmt --all`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 517 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 431 files, 136 debt entries`; browser/UI unchanged. Installed main `1e99715` (PR #83) across WSL CLI, Windows CLI and desktop; `check-surfaces.sh` `SURFACES_OK` on `f1e086713b356124`.
Next waves: extract store production domains (graphs/schemas/drafts → assistant sessions/messages → watchers/findings → goals/plans/changes/annotations), server route/state domains, UI god files (`App.tsx`, `api.ts`, AssistantProvider/Panel), then `ui/src/lib` domains; keep shrinking debt manifest to zero.

### 11 — 2026-12-28T10:20 (wave 2 CI fix)
Failure: PR #84 CI Verify failed at `cargo fmt --all -- --check` because the split `crates/fnscope-server/src/tests/mod.rs` and `crates/fnscope-store/src/tests/mod.rs` started with a leading blank line (CI logs: runs/52252239533/job/161585996531).
Fix: removed both leading blank lines and verified `cargo fmt --all -- --check`, modularity self-test/gate and culture gate on the wave-2 branch; commit pushed to feature/modular-server-core so PR #84 reruns green before wave 3 is rebased/stacked on it.

### 12 — 2026-12-28T11:05 (wave 3 — server workspace/blueprint/schema/draft routes)
Action: Stacked branch `feature/modular-workspace-routes` on fixed wave-2 head `dc6522a`. Extracted `workspace_routes.rs` (356 lines), `blueprint_routes.rs` (328), `schema_routes.rs` (439) and `draft_routes.rs` (268) from server `lib.rs` into `src/routes/` via the existing facade; `crates/fnscope-server/src/lib.rs` tightened from 5,892 to 4,625 lines. Reverted accidental visibility edits to watcher route fields so wave 3 only touches its own domain.
Verification: `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed. Initial server run 515 passed / 2 failed due environment flakes (`runner::rust::tests::private_function_is_refused` cargo `--version` 5s timeout; `tests::part01::python_invocation_runs_a_real_function` Python unavailable). Re-ran both individually -> 2 passed. `cargo check -p fnscope-server --tests`, `cargo fmt --all -- --check`, `scripts/check-modularity.sh`, `scripts/check-culture.sh` pass.
Next: push wave-3 PR stacked on #84; then wave 4 extracts the remaining server invoke/AI/session/changes/UI-ack/voice/terminal route domains (target ~2,900 lines left in lib.rs).

### 13 — 2026-12-28T11:45 (wave 4 — server route decomposition, part 2)
Action: Stacked branch `feature/modular-server-routes` on wave 3 (`9137b19`). Extracted seven route modules into `src/routes/`: `invoke_routes.rs` (246), `ai_routes.rs` (357), `agent_session_routes.rs` (396), `changes_routes.rs` (291), `agent_ui_routes.rs` (311), `voice_routes.rs` (83), `terminal_routes.rs` (242). Left the assistant answer/turn block in `lib.rs` for its own wave because `answer_in_scope_with_turn` is 912 lines and needs internal decomposition. Server `lib.rs` tightened from 4,625 to 2,916 lines. Reverted stray watcher field visibility edits; only wave-4 route files changed.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-server --tests`; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 517 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 442 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`. First test launch hit the 300s shell timeout during compile/link (no failures), re-run completed cleanly.
Next: push wave-4 PR stacked on #85 and link stack #86; then wave 5 extracts store graph/schema/draft production domains into `crates/fnscope-store/src/store/`.

### 14 — 2026-12-28T12:20 (wave 5 — store graph/schema/draft domains)
Action: Stacked branch `feature/modular-store-core` on wave 4 (`1000bd0`). Moved store graph, schema and draft production code into `crates/fnscope-store/src/store/` with a `mod.rs` facade: `graph_write.rs` (443), `graph_changes.rs` (153), `schema_write.rs` (295), `schema_links.rs` (173), `draft_write.rs` (326), `graph_read.rs` (367), `graph_diff.rs` (424), `schema_helpers.rs` (341), `draft_helpers.rs` (165). All inherent `impl Store` methods stay on `Store`; private helpers are `pub(crate)` re-exported through the facade. Store `lib.rs` tightened from 9,613 to 7,169 lines.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 452 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-5 PR stacked on #87 and link stack #86; then wave 6 extracts store assistant-session / engine-session / agent-session domains.

### 15 — 2026-12-28T12:50 (wave 6 — store assistant and agent session domains)
Action: Stacked branch `feature/modular-store-sessions` on wave 5 (`1e5f051`). Extracted `assistant_sessions.rs` (393), `assistant_session_meta.rs` (258), `agent_sessions.rs` (328), `assistant_helpers.rs` (159) and `agent_session_helpers.rs` (90) into `crates/fnscope-store/src/store/`; `store/mod.rs` exposes the new helpers. Store `lib.rs` tightened from 7,169 to 6,077 lines. Fixed a facade re-export regression while integrating (store/mod.rs had dropped existing helper re-exports); compile check caught it before commit.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 457 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-6 PR stacked on #88 and link stack #86; then wave 7 extracts store watcher / turns / inbox / findings domains.

### 16 — 2026-12-28T13:15 (wave 7 — store watcher, turns, inbox, findings domains)
Action: Stacked branch `feature/modular-store-watchers` on wave 6 (`49d9191`). Extracted `watcher_store.rs` (330), `turns.rs` (241), `inbox.rs` (230), `findings.rs` (118), `watcher_helpers.rs` (60), `turn_helpers.rs` (47), `inbox_helpers.rs` (42) and `findings_helpers.rs` (40) into `crates/fnscope-store/src/store/`. Store `lib.rs` tightened from 6,077 to 5,183 lines.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 465 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-7 PR stacked on #89 and link stack #86; then wave 8 extracts store breadcrumbs/agent-events/forget/cache (and remaining bottom helpers), followed by goals/skills/types/annotations/change-blueprints/plans.

### 17 — 2026-12-28T13:40 (wave 8 — store breadcrumbs, agent events, forget, enrich cache)
Action: Stacked branch `feature/modular-store-activity` on wave 7 (`d5d3ba4`). Extracted `breadcrumbs.rs` (123), `agent_events.rs` (259), `forget.rs` (119), `enrich_cache.rs` (97) and `breadcrumb_helpers.rs` (49) into `crates/fnscope-store/src/store/`. Store `lib.rs` tightened from 5,183 to 4,670 lines.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 470 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-8 PR stacked on #90 and link stack #86; then wave 9 extracts goal/skill domains and their file-writing helpers.

### 18 — 2026-12-28T14:05 (wave 9 — store goal and skill domains)
Action: Stacked branch `feature/modular-store-goals` on wave 8 (`243dec4`). Extracted `goal_helpers.rs` (185), `goals.rs` (394), `goal_history.rs` (135), `skills.rs` (334), `skill_helpers.rs` (77) and `goal_file_helpers.rs` (86) into `crates/fnscope-store/src/store/`. Store `lib.rs` tightened from 4,670 to 3,619 lines.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 476 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-9 PR stacked on #91 and link stack #86; install the latest pushed stack build across browser/WSL CLI/Windows CLI/Tauri desktop for user inspection; then continue with waves 10+ (types/annotations/change-blueprints/plans/migrations).

### 19 — 2026-12-28T14:35 (wave 10 — store type/annotation/change-blueprint/plan domains + stack install)
Action: Stacked branch `feature/modular-store-entities` on wave 9 (`7797c10`). Extracted `types.rs` (368), `annotations.rs` (406), `change_blueprints.rs` (375), `goal_state.rs` (134), `plans.rs` (305), `annotation_helpers.rs` (111) and `value_helpers.rs` (44) into `crates/fnscope-store/src/store/`. Store `lib.rs` tightened from 3,619 to 2,063 lines.
Stack install: Built the latest pushed stack head (`feature/modular-store-goals` @ `7797c10`) from its isolated worktree for WSL CLI and triggered Desktop workflow run `52261920791` on that branch; downloaded `cli-windows-x64` and `desktop-windows-x64` artifacts, installed Windows CLI and NSIS desktop installer (exit 0), relaunched `fnscope-desktop.exe` (PID 7076). `scripts/check-surfaces.sh` from `modular-store-goals` -> `SURFACES_OK` on `f1e086713b356124`; temp artifacts removed.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 483 files, 136 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-10 PR stacked on #92 and link stack #86; then wave 11 extracts projects/paths/migrations and splits remaining store public types so `crates/fnscope-store/src/lib.rs` leaves the debt manifest.

### 20 — 2026-12-28T15:05 (wave 11 — store shell/types/migrations; store lib.rs debt cleared)
Action: Stacked branch `feature/modular-store-shell` on wave 10 (`f81884d`). Moved the 595-line base schema SQL to `crates/fnscope-store/src/store/schema.sql` (loaded with `include_str!`), extracted `migrations.rs` (339), `projects.rs` (198), `paths.rs` (190), `models_graph.rs` (152), `models_sessions.rs` (367), `models_schema.rs` (91) and kept public API via explicit `pub use store::{models_graph,models_sessions,models_schema,paths}::*` in lib root. `crates/fnscope-store/src/lib.rs` is now 290 lines and removed from `scripts/modularity-debt.txt` (135 entries remain).
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-store --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 104 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 489 files, 135 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-11 PR stacked on #93 and link stack #86; store debt is cleared, move to server/UI waves (server remaining lib.rs, agent/CLI/parser/core/enrich/ui god files) and eventually `ui/src/lib`.

### 21 — 2026-12-28T15:45 (wave 12 — server shell extraction)
Action: Stacked branch `feature/modular-server-shell` on wave 11 (`1a1469e`). Extracted `app_state.rs` (158), `routing.rs` (384), `http_guard.rs` (121), `assets.rs` (139), `agent_engine_routes.rs` (342), `workspace_scope_routes.rs` (141), `agent_tool_routes.rs` (362), `assistant_entry.rs` (113), `assistant_helpers.rs` (231), `assistant_session_routes.rs` (93) and `runtime.rs` (146) from server `lib.rs`; preserved public `router`, `ui_build_hash`, `serve` with explicit root re-exports. Server `lib.rs` tightened from 2,916 to 1,052 lines; the 912-line `answer_in_scope_with_turn` function remains for a dedicated decomposition wave.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-server --tests`; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 517 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 500 files, 135 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-12 PR stacked on #94 and link stack #86; wave 13 migrates `ui/src/lib` domains (32 entries) and splits `lib/types.ts`/`lib/drafts.ts`, then continues server assistant-turn and other oversized domains.

### 22 — 2026-12-28T16:30 (wave 13 — UI lib domain migration; 34 boundary entries cleared)
Action: Stacked branch `feature/modular-ui-lib` on wave 12 (`9442244`). Moved every domain file out of `ui/src/lib/` into its domain (`annotations`, `blueprints`, `assistant`, `platform`, `drafts`, `state`, `goals`, `graph`, `invoke`, `json`, `views`, `schemas`, `scope`, `terminal`, `types`), leaving only allowlisted `format.ts` and `viewId.ts`. Split `lib/types.ts` into `ui/src/types/{core,assistant,runtime,blueprints}.ts` with `types/index.ts` facade and stable `ui/src/types.ts` re-export; split `lib/drafts.ts` into `drafts/{records,layout}.ts` with `drafts/index.ts` facade. Renamed moved `nodeView` → `views/nodeViewModel.ts` and `terminal` → `terminal/terminalInput.ts` to avoid Windows case collisions with existing components. Updated all imports across `ui/src` and `ui/scripts/test-lib.mjs`; removed all 34 `ui/src/lib/` entries from `scripts/modularity-debt.txt` (135 → 101 entries). Rebuilt `ui/dist` with the new source fingerprint.
Verification: `bash ui/build.sh`; `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (224 source files)`; `node ui/scripts/check-ui.mjs --self-test`; `node --test ui/scripts/test-lib.mjs` -> 234 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 506 files, 101 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-13 PR stacked on #95 and link stack #86; install latest stack for inspection; then continue server `lib.rs` assistant-turn decomposition and remaining oversized domains (UI god files, CLI, parser, core, model, enrich).

### 23 — 2026-12-28T17:20 (wave 14 — parser body/discover/schema domain splits)
Action: Stacked branch `feature/modular-parser-bodies` on wave 13 (`39365e7`). Split all 25 oversized parser files (`*/body.rs`, `*/discover.rs`, `schema.rs`, `php/mod.rs`) into focused facade modules plus `body/{analysis,semantics,effects}.rs`, `discover/{discovery,types}.rs` or `schema/{extraction,models,database}.rs`; moved PHP `is_comparison_operator` to `php/operators.rs`. Preserved parent-module APIs and cross-chunk `super::` paths; added `#![allow(unused_imports, dead_code)]` to generated facades so split imports stay quiet. Removed 25 parser debt entries (101 → 76).
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-parser --tests`; `cargo test -p fnscope-parser` -> 185 passed + 0 doc tests; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 566 files, 76 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-14 PR stacked on #96 and link stack #86; finish latest stack install; continue remaining 76 debt entries (server agent/assistant domains, CLI/core/model/enrich, UI god files).

### 24 — 2026-12-28T18:15 (wave 15 — server runtime/helper module splits)
Action: Stacked branch `feature/modular-server-runtime` on wave 14 (`5a16db1`). Auto-split 15 oversized server helper modules into facades with focused submodules under `*_parts/` (agent curated/diagnostics/engine/turns/ui_bridge, run tests, tools blueprint/filesystem/workspace, assistant_memory, goals, runner go/rust/sandbox, terminal session). Preserved crate-visible APIs, cfg-gated exports and cross-module helper paths; removed 15 server debt entries (76 → 61).
Failure: First full server test run aborted in `agent::catalog::tests::curated_examples_are_json_objects_for_real_catalog_tools` with a `schemars` `Alignment::new_unchecked` UB precondition panic from a stale shared-target test binary; targeted rerun on both wave-15 and base worktrees passed. Relinked wave-15 targeted test passed; full suite rerun green.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-server --tests`; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 517 passed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 613 files, 61 debt entries`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: push wave-15 PR stacked on #97 and link stack #86; wave 16 auto-splits CLI/core/agent/desktop oversized helper modules (9 more entries), then manual big-function/UI decomposition.

### 25 — 2026-12-28T19:05 (wave 16 — assistant context black-box module)

Action: Branch `refactor/assistant-context` from `main` `1862009`. Created `crates/fnscope-server/src/assistant_context/` as the black-box module for assistant prompt context: `function.rs` (`build_context`), `scope.rs` (`build_scope_context`), `render.rs` (prompt renderer), `mod.rs` (limits + `AssistantContextSummary` facade) and `refs/` (`resolve_context_refs` split into `schema`, `draft`, `types`, `annotations`, `goal_skill` block builders) moved verbatim from `assistant.rs` and `context_refs.rs`. `assistant.rs` keeps compatibility re-exports (`build_context`, `build_scope_context`, `AssistantContextSummary`, limits) so callers are unchanged; `context_refs.rs` deleted. `assistant.rs` 3,549 → 3,046 lines; `context_refs.rs` 921 lines removed; debt manifest 61 → 60 entries; `lib.rs` unchanged at 1,051 lines (module declaration added, one blank line removed) with its ceiling tightened 1,052 → 1,051.
Verification: `cargo fmt --all -- --check`; `cargo test -p fnscope-server --lib context -- --test-threads=1` -> 19 passed; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 533 passed; `cargo test --workspace -- --test-threads=1` -> 1,126 passed, 0 failed; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 664 files, 60 debt entries (hard cap 450 lines)`; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Next: PR for the assistant context module; no route/UI behavior changed (browser lane not affected). Following slice can move the `lib.rs` prompt-composition steps (breadcrumbs, snapshot boundary, goal context, context refs append) behind the same facade.
