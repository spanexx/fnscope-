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
