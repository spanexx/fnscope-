# Goal — surgical corrections stack (2026-12-31)

## Outcome

Deliver the user-reported surgical corrections on top of the unmerged assistant-kernel stack
(`feat/assistant-kernel` → `feat/assistant-waits` → `feat/assistant-subagents` →
`feat/assistant-chat-ui`): each correction is a stacked branch/PR, verified locally, installed on
all four surfaces, and **not merged** without explicit human approval.

## Corrections (user wording / meaning)

1. Detached/large-screen file editor hangs on `Loading ...` / `Reading the file from disk.` while
   the docked small-screen editor works.
2. `Code run` rows must show actual script/input, nested calls and output/result; Grep must not
   appear to spin with no preview; Read must support targeted line ranges; independent read-only
   tools run concurrently; an empty/failed final answer retries or reports state instead of
   `The assistant returned no answer.`; no terminal window flash on agent thinking/tools.
3. After restart, in-flight assistant turns continue instead of sealing with a sidecar
   connection error; composer draft state persists across restart.
4. OpenCode-style compaction: auto-detect the selected LLM's context window (not a fixed 200k),
   queue manual `/compact` while busy, show queued/running/compacted state in chat and let the
   user inspect the compacted summary.
5. Assistant must not stop prematurely with no reason; repeated identical "I'll re-establish
   state..." / `Code.run` turns must be diagnosed and guarded against.
6. Use the orchestrator: disjoint worktrees/subagents, explicit models, OpenCode reference check
   before implementation.

## Acceptance evidence

- Per-correction PR stacked on the previous branch (not merged), source tests + Rust/UI gates.
- Fresh-server browser lane with screenshots under `.reports/surgical-corrections/` for UI/runtime changes.
- Final local CI replica on top branch; WSL CLI, Windows CLI, browser bundle and Tauri desktop
  rebuilt/reinstalled; `bash scripts/check-surfaces.sh` → `SURFACES_OK`.
- No stale servers/worktrees/temp logs left behind.

## Stack plan

| # | Branch | Base | PR | Status |
|---|---|---|---|---|
| 1 | `fix/detached-file-loading` | `feat/assistant-chat-ui` | #152 | pushed; UI 270 pass, UI_CHECK_OK |
| 2 | `fix/code-run-tools` | `fix/detached-file-loading` | pending | in progress |
| 3 | `fix/restart-resume` | `fix/code-run-tools` | pending | pending |
| 4 | `feat/assistant-compaction` | `fix/restart-resume` | pending | scout complete, pending impl |
| 5 | `fix/assistant-premature-stop` | `feat/assistant-compaction` | pending | scout running |

## Iteration ledger

### 2026-12-31 — correction 1 (`fix/detached-file-loading`, `656d192`, PR #152)

- Action: skip `App` scope-event SSE in panel windows; skip `AssistantProvider` SSE outside
  main/assistant panel; prefer URL `PANEL_SCOPE` on panel boot.
- Verification: browser reproduction confirmed no `/file/content` before; UI `270 passed`,
  `UI_CHECK_OK (324 source files)`, `CULTURE_OK`, `MODULARITY_OK`; pushed PR #152.
- Next: correction 2.

### 2026-12-31 — correction 2 (`fix/code-run-tools`, in progress)

- Action: preserve `ActionProposed.args` code/command preview in `ScopeEventStep.input`; new
  `CodeRunCard` with script, nested calls, result, logs and raw JSON; route `code.run` through
  orchestrator card; open small Read/Grep previews by default; add `startLine`/`endLine` to
  `workspace.read_file`; parallel read-only tool batches; empty-final retry/fallback; hide
  console windows on shared runner, MCP and git child processes; split capped Rust/UI modules
  and tighten modularity debt.
- Verification so far: `cargo fmt --all -- --check` clean; `cargo check -p fnscope-agent -p
  fnscope-server` passed; `read_file_accepts_start_and_end_line_ranges` passed; UI `271 passed,
  0 failed`; `UI_CHECK_OK (328 source files)`; `bash ui/build.sh` passed.
- Next: commit + push + PR, then start parallel correction 3/4/5 worktrees.

### 2026-12-31 — corrections 3-5 + local verification gate

- PR #153 `fix/code-run-tools`: pushed `8dc0b90` after `verify-local.sh` → `LOCAL_VERIFY_OK
  tree=a335d91ac4edfa5f456684268ab5ca574649255a`; pre-push hook accepted with
  `LOCAL_VERIFY_STAMP_OK`. Includes clean-source `ui/dist` stamp fix, culture-gate hooks/docs,
  controller test import, and Code Mode manifest budget fit.
- Local branches committed by subagents: `fix/restart-resume` `dd33f12`; `feat/assistant-compaction`
  backend `9ca7e66` + UI `5f01f35`; `fix/assistant-reliability` loop `0c756e4`, REPL `bcd6dbf`,
  OpenCode errors `4bae429`, stop-reason UI `ae2e748`, question routing `e13bf6e`; runtime UX
  composer models `f53a0a7` + API operator `e8f544f`. Integrated sequentially into
  `fix/runtime-ui`; conflicts resolved and `MODULARITY_OK` (875 files, 58 debt entries).
- Next: full local verification on `fix/runtime-ui`, push stacked PRs with stamps, browser lane,
  critic check, four-surface install.

### 2026-12-31 — corrections 6-10 + watcher/service plans

- `fix/runtime-switch` (`db76931`): optimistic runtime/model/thinking/agent/tool-mode/profile
  switches, stale runtime pill fix, cross-window `fnscope-ai-sync`, inline switch notices.
- `feat/assistant-polish` (`ceb5050`): collapsed CodeRun cards by default, durable answered
  question history, bounded left-rail Active subagents card (black-box `subagentRail.ts`),
  compaction visual verified; docs pack + concept card.
- `fix/step-limit-continue` (`de4da56`): soft 24-step chunk with LLM progress classifier,
  auto-continue cap 3/hard cap 192, fail-closed AskUser, cancel-aware Continue route and
  `StepLimitNotice` UI; D-133 + `.reports/goal-step-limit-watcher.md`.
- `feat/zed-header` (`f56eda4`): inline Zed-style File/Edit/View/Help menus, sun/moon theme
  pill, status-bar Types/Models + Plan by patch, Goal/Skills removed from nav, create
  file/folder anytime with explorer reveal.
- `fix/network-retry` (`f73a8ab` + `16f3904`): cancellable 8-attempt provider retry with
  Retry-After/backoff, transient live retry events, UI retry waiting/reconnected rows.
- `docs/watcher-and-daemon-plan` (`fa499e5`): locked plans for cooperating watchers
  (claims/liveness/state revalidation) and a per-user persistent underground service.
- Integration branch `integration/surgical-stack` combines all above plus PR #156 browser
  guards for local verification and four-surface installation; PRs remain unmerged.
- Next: full local `verify-local.sh`, push stacked PRs with stamps, browser evidence, surface
  installs (`check-surfaces.sh`), cleanup.
