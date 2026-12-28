# Goal: FN Scope assistant UI upgrade + Blueprint Issues modal

Date: 2026-12-27
Model policy: session default.

## Contract

- **Outcome** — The assistant drawer/window matches the reference mockups' calm borderless
  action stream inside FN Scope's warm dark graphite + amber tokens, the Blueprint strip opens a
  dismissible Blueprint Issues modal backed by an internal inspection model (five deterministic
  checks, server-merged auto-fixes, durable `agent`-authored anchored annotations), and the
  browser, WSL CLI, Windows CLI and installed Tauri desktop surfaces all carry the same UI.
- **Acceptance evidence** (proposed under delegated authority, recorded in
  `docs/features/assistant-ui-upgrade/GRILL-assistant-ui-upgrade.txt`):
  - `npm --prefix ui test` -> all tests pass (existing 221 plus new helper/API/source tests).
  - `npm --prefix ui run check` -> `UI_CHECK_OK`.
  - `bash ui/build.sh` -> four `ui/dist` assets built and stamped.
  - `bash scripts/check-culture.sh` -> `CULTURE_OK`.
  - `cargo fmt --all -- --check` and `cargo test --workspace` -> pass.
  - `bash scripts/check-surfaces.sh` -> `SURFACES_OK` after rebuilding/reinstalling surfaces.
  - Browser walkthrough at docked ~520px and detached ~1440px: header popover, flattened
    Blueprint strip, Blueprint Issues modal open/re-check/fix/annotate/close, no console errors.
- **Scope** — UI under `ui/src/{assistant,lib,components,views}` and `ui/src/{App.tsx,api.ts,input.css}`;
  additive backend model/store/server/agent changes for inspection, anchored agent annotations
  and structured OpenCode observations; feature pack, ADR, contract and drift docs. No palette
  change, no `ViewId`/`ScreenSnapshot` mutation, no watcher/main isolation change, no release tag.
- **Authority** — delegated by the user ("make the decisions yourself", 2026-12-27); human gates
  (commit, push, PR/merge, release blessing) stay with the user per `AGENTS.md` and the human
  gates are not waived.
- **Budget** — at most two attempts per failure class before reporting a blocker; bounded builds
  run detached with logs outside the repo; full gates run once at the end.
- **Stop conditions** — hard human gate, locked contract change needed, scope expansion, rules
  conflict, repeated failure, or budget exhaustion.

## Process

Route: `feature-pipeline` (new capability/surface) with locked GRILL written from the user's
request and delegated decisions; isolated worktree via `agent-worktree`.
Worktree: `fnscope-worktrees/fnscope/feature-assistant-ui-upgrade` (branch
`feature/assistant-ui-upgrade`, base `main` `566f4b7`; created with `--allow-dirty` because the
main tree carries two unrelated untracked files that do not enter this branch).

## Iterations

### 1 — 2026-12-27 (activation, plan, baseline)

Action: created worktree and baseline UI test run.
Verification: `npm --prefix ui test` -> tests 221, pass 221, fail 0.
Verdict: pass (baseline green; plan documented in feature pack GRILL/PRD-TRD/IMPL + ADR 0010).
Failure class: none
Pivot: none
Next: Phase 1 — model/store/core/server inspect + anchored annotations + OpenCode observation
enrichment.

### 2 — 2026-12-27 (Phase 1+2+3 implementation)

Action: added additive model/store schema 30/core inspect builder/server routes+helpers/agent
tool `workspace.inspectBlueprint`/annotation anchors/native OpenCode observation enrichment;
built header popover, flattened Blueprint strip, Blueprint Issues modal, stream formatter
(file cards, token diffs, search/shell/test blocks, quiet thoughts), side rail, live status
strip, composer CSS/column, sticker bar placement and App wiring.
Verification:
- `npm --prefix ui test` -> tests 229, pass 229, fail 0 (221 existing + 8 new tests).
- `npm --prefix ui run check:source` -> `UI_CHECK_OK (202 files, source only)`.
- `bash ui/build.sh` (WSL with Windows esbuild via `ESBUILD_BINARY_PATH`) -> four dist assets built.
- `cargo test -p fnscope-store --lib -- --test-threads=1 schema_thirty_tests` -> 1 passed.
Verdict: pass (backend targeted tests for code_manifest/guidance/golden manifest being re-run).
Failure class: code_manifest 6 KB description budget exceeded by the new tool line (fixed by
trimming `CALL_RULES` copy); `parseSearchRun` returned shell rows as grep rows (fixed by
returning null for Shell verb).
Pivot: none
Next: finish targeted backend tests, full gates, build debug server for browser visual checks at
docked ~520px and detached ~1440px plus modal open/fix/annotate/close, then surfaces.

### 3 — 2026-12-27 (browser verification on debug server)

Action: built debug `fnscope` binary from this worktree, started it detached on port 4321 with a
temporary project/db, seeded Wallet + empty AuditEvent schemas and two drafts, then deleted the
peer draft to produce a real dangling draft edge. Verified in the in-app browser at 1126x920:
- Docked 519px width (assistantWidth 520): single header line, pill `OpenCode · MCP · 1`,
  flattened strip `Blueprint · Not run · 2 steps · 0 callers`, compact composer, live strip.
- Session pill popover: ENGINE `OpenCode Live`, MODE switch `MCP` active; clicking `Both`
  persisted `toolMode=both` via `/api/ai/settings`, pill became `OpenCode · Both · 1` and toast
  `Tool mode set to Both` appeared; SESSION / SESSIONS (1) / Clear / Export / Dock / Settings
  rendered; Esc closed the popover.
- Inspect opened the Blueprint Issues modal: summary `3 issues · 1 auto-fixable · 2 need review`,
  AUTO-FIXABLE (1) + NEEDS REVIEW / ANNOTATION (2), footer `1 auto-fix selected · 0 annotations
  queued`. Per-row Create Annotation on an already-noted schema returned skipped and showed
  `Annotation created` + toast "Already recorded as an active annotation". Batch Create
  Annotations (1) created a third agent note for annotations-active; Re-check refreshed to
  `3 active annotation(s)`. Apply Auto-Fixes (1) pruned the dangling edge (API drafts returned
  `edges: []`), re-ran the inspection, and the strip updated to `Blueprint · 2 issues · 2 steps ·
  0 callers` with toast "Applied 1 auto-fix". Dismiss hid the info row (summary `1 issue`);
  filter tab Warnings (1) showed only schema-empty; Esc and backdrop click closed the modal;
  zero console errors.
- Detached `?panel=assistant` at 1126px: side rail rendered Tasks, Watchers and Blueprint State
  (drafts loadWallet()), sticker bar hidden, transcript/composer centered column visible.
Verification: browser evaluate/screenshot evidence above; `npm --prefix ui test` -> 230 pass
(added SSR render test of file card, token diff, search row, shell Exit 1 and test card);
`bash scripts/check-culture.sh` -> CULTURE_OK; targeted Rust tests description budget / CLI
guidance / golden manifest / schema_thirty_tests all pass.
Verdict: pass (found and fixed: no-fn header showed "project · project"; docked Dock stayed
enabled; column width now `62cqw` of the panel container so the side rail never shrinks it;
example-draft dialog chevron unused).
Failure class: rustc LLVM OOM on parallel debug link under 3.7 GB WSL RAM; retried with `-j 1`
and it succeeded.
Pivot: none
Next: full workspace gates, rebuild final debug binary for a last visual check of the cqw/header
fixes, release rebuild for WSL CLI and Windows CLI surfaces; desktop continues to be blocked on
the commit/push/CI human gate.

### 4 — 2026-12-27 (machine restart, full workspace gate)

Action: machine restarted while the first full `cargo test --workspace` run was mid-compile;
resumed from the persisted worktree. Re-ran UI build, `check-ui --source`, `npm --prefix ui test`
(230 pass) and `bash scripts/check-culture.sh` (`CULTURE_OK`). The shared target dir carried a
corrupt fnscope test binary from the interrupted build (`code::tests::arguments_come_from_a_script_or_an_explicit_json_object`
died with SIGTRAP outside any changed code); `cargo clean -p fnscope` followed by the single test
passed (1 passed). Re-launched `cargo fmt --all -- --check` + `cargo test --workspace
-- --test-threads=1` in the background with the log outside the repo.
Failure class: corrupted incremental/link artifact after mid-build interruption.
Pivot: cleaned only the `fnscope` package artifacts in the shared target dir, then re-ran.
Next: read full workspace test result, then rebuild final debug binary for browser re-check and
release binaries for WSL/Windows CLI surfaces.

### 5 — 2026-12-27 (CLI compact catalog budget)

Action: full workspace run reached `fnscope --bin fnscope`; `compact_list_stays_under_the_budget_and_has_no_schemas`
failed with `compact list is 3045 chars` (> 3000) because the new `workspace.inspectBlueprint`
line adds one summary entry. Lowered `SUMMARY_MAX` in `crates/fnscope-cli/src/tool.rs` from 21
to 20 (budget unchanged); single test re-run -> `test result: ok. 1 passed; 0 failed`.
Failure class: tool catalog size budget.
Pivot: trim the shared summary width rather than weakening the 3000-char budget.
Next: rerun full `cargo test --workspace`.

### 6 — 2026-12-27 (full workspace gate green)

Action: re-ran `cargo fmt --all -- --check` and `cargo test --workspace -- --test-threads=1`.
Verification: log at Windows temp `fnscope-full-cargo.log` -> `EXIT=0`; 17 `test result: ok`
targets summing 1080 passed, 0 failed; `BAD_LINES=0` for FAILED/panicked/error. Key targets:
fnscope-server 500 passed, fnscope-store 185 passed, fnscope-cli bin 107 passed, fnscope-core 79
passed, fnscope-model 54 passed.
Verdict: pass
Failure class: none
Pivot: none
Next: rebuild final debug/release binaries; install WSL + Windows CLI surfaces; final browser
re-check; record desktop surface status.

### 7 — 2026-12-27 (final binaries, browser re-check, surface gate)

Action: rebuilt debug binary (embedded stamp `f631a016968d71f7`), re-ran final browser checks,
then built release binaries for WSL and Windows GNU and installed both CLIs.
Verification:
- Final browser check: detached `?panel=assistant` at 1126px -> `.assistant-col` 698.1px
  (62% of panel), rail 236px, sticker bar `hidden`, header `Default`; docked 519px -> header
  `Default`, Graphite tokens, zero console errors; test server stopped and port 4321 free.
- `bash scripts/check-surfaces.sh` -> browser PASS, wsl cli PASS, windows cli PASS on
  `f631a016968d71f7`; `tauri desktop` FAIL because `/mnt/c/.../fnscope-desktop.exe` carried
  stamp `8f5043f08cd5fe50` from the concurrent `feature/turn-controller` agent's install. The
  desktop app cannot match two unmerged branches at once; rebuilding it from the integrated
  main tree is the user-only commit/push/CI gate.
- Cleanup: removed the `ui/node_modules` junction, temp project dirs and scratch logs; port 4321
  is free; `bash scripts/check-culture.sh` -> `CULTURE_OK`.
Verdict: pass for delegated scope; halted at human gate for commit/push/PR and Tauri desktop
artifact rebuild (per Goal Contract and AGENTS.md).
Failure class: shared-surface race between concurrent worktrees (desktop/wsl stamp overwritten by
the other agent); not a code failure.
Pivot: none
Next: user/orchestrator reviews the worktree diff, commits/pushes, runs the Desktop workflow from
the integrated tree, installs the desktop bundle and Windows CLI from the same run, then re-runs
`bash scripts/check-surfaces.sh` for `SURFACES_OK`.

### 8 — 2026-12-27 (header feedback: single trigger + squarer radius)

Action: user reported that the left title, `⋯` button and session pill all opened the same
popover, and that the pill was too rounded. Made the left title a static label (no click, no
caret), removed the duplicate `⋯` button (and `MoreHorizontal` import), changed the session pill
from `rounded-full` to `rounded-lg` (6px) and the popover from `rounded-xl` to `rounded-lg`.
Verification: `npm --prefix ui test` -> 230 pass, 0 fail (source assertions added for one trigger
and 6px radii); `npm --prefix ui run check` -> `UI_CHECK_OK`; `bash ui/build.sh` -> assets with
UI hash `f64ddd7f770caf1b`; rebuilt debug binary and re-checked live in browser (title tag DIV,
no `Assistant options` button, computed pill/popover radius 6px, header buttons only pill/float/
close + popover controls); browser tab reloaded at `http://127.0.0.1:4321/`.
Verdict: pass.
Failure class: none (feedback fix).
Pivot: none.
Next: user asked "build and install windows app for my revision".

### 9 — 2026-12-27 (user-authorized commit/push + Windows app install)

Authorization: user request "build and install windows app for my revision"; recorded in GRILL
header as a human-gate waiver limited to committing and pushing `feature/assistant-ui-upgrade`
and dispatching the `Desktop` workflow with `publish=false`; no merge or release.
Action: committed 48 explicit paths as `fbc07b7` (`feat(assistant): upgrade stream UI and add
Blueprint Issues modal`), pushed `feature/assistant-ui-upgrade` to origin, dispatched
`gh workflow run Desktop --ref feature/assistant-ui-upgrade -f publish=false`.
Verification: run `52166214203` succeeded (Windows x64 6m29s, Linux x64 4m01s, Windows CLI 3m06s);
downloaded `desktop-windows-x64` (NSIS `fnscope_0.20.0_x64-setup.exe`, MSI) and
`cli-windows-x64`; closed the running desktop app, ran the NSIS installer silent (`NSIS_EXIT=0`),
installed the Windows CLI with `bash scripts/install-windows-cli.sh` (stamp
`f64ddd7f770caf1b`), replaced the WSL CLI with the matching release binary, and relaunched the
installed `fnscope-desktop.exe`. `bash scripts/check-surfaces.sh` ->
`SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources
f64ddd7f770caf1b`.
Verdict: pass.
Failure class: none.
Pivot: none.
Next: stop temporary demo server on 4321, remove temp logs/artifacts; leave PR merge/release to
the user.

### 10 — 2026-12-27 (post-install feedback fixes)

Action:
1. Docked TASKS/WATCHERS stickers restored to the panel-divider edge (not inside the panel);
   floating inline sticker popovers now float absolutely so opening them never reflows/pushes
   the transcript.
2. `workspace.generateCode` only lists `created`/`updated` files in its `changes` payload and
   marks `created`; the UI file-change parser drops unchanged rows (no diff, 0 counters, not
   created), so a 7-file write lists only real edits.
3. Server inspection suppresses issues already tracked by an active agent note (`Issue key:` in
   body); creating an annotation replaces the duplicate issue row with the single
   `annotations-active` row. Resolving/dismissing the note lets an unresolved issue return.
4. Transcript bottom padding raised to `pb-5` and composer top padding to `pt-3` so the last
   message/actions no longer sit against the composer card.
Verification: `npm --prefix ui test` -> 231 pass (added generateCode unchanged-file test;
sticker placement assertion updated to floating popover); `npm --prefix ui run check` ->
`UI_CHECK_OK`; `bash ui/build.sh` -> new UI hash; `cargo test -p fnscope-server --lib
blueprint_inspect` -> 2 passed (new suppression test + fix test); `bash scripts/check-culture.sh`
-> `CULTURE_OK`.
Verdict: pass.
Next: commit/push fix, rebuild/install Windows app from the branch via Desktop workflow.

### 11 — 2026-12-27 (feedback fix shipped to Windows app)

Action: committed `8c4e244` (`fix(assistant): restore docked stickers and de-duplicate issue
triage`) and pushed to `feature/assistant-ui-upgrade`; dispatched Desktop workflow run
`52170282125` (`publish=false`), which succeeded and produced artifacts for UI hash
`c81d1fc1a4894c8e`; downloaded `desktop-windows-x64` (NSIS) and `cli-windows-x64`; closed the
running desktop app, ran the NSIS installer silent (`NSIS_EXIT=0`, installed exe 22:00:04),
installed the Windows CLI with `scripts/install-windows-cli.sh` (stamp `c81d1fc1a4894c8e`).
Verification: `npm --prefix ui test` -> 231 pass; `npm --prefix ui run check` -> `UI_CHECK_OK`;
`cargo test -p fnscope-server --lib blueprint_inspect` -> 2 pass; server lib full run ->
500 passed, 1 failed (`runner::python::tests::bad_receiver_arguments_name_the_constructor_error`,
environmental: "no Python 3 interpreter found" in WSL after restart; unrelated to these
changes). Rebuilt the WSL CLI release from this tree (3m18s), copied it over `~/.local/bin/fnscope`,
relaunched the installed desktop app (window "fnscope") and ran `bash scripts/check-surfaces.sh`
-> `SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources
c81d1fc1a4894c8e`.
