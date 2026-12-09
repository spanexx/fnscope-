# Ledger — hybrid multi-terminal

## 2026-12-09 — route

- **Source:** `hybrid_multi_terminal_agent_control_specification.md`.
- **Route:** feature, three stacked layers (PTY registry → xterm tabs → agent verbs). The plan is
  `PLAN-hybrid-terminal.md`; it replaces the supplied prompts with the real `AppState`/router,
  CSP, build and action-bus surfaces.
- **Base:** `origin/main` at `57b4071` (PR #17 merged). No version bump, installer rebuild or tag.
- **Worker roster (free/cheap first):**
  - implementation `subq-savant-1.4-free#max` (PTY input defect, item 1)
  - scout `beam-contributor#max` (xterm UI integration map)
  - reviewer/critic chosen after the first integration wave
- **Fast-mode exception:** the worker may run scoped tests in its own worktree; the orchestrator
  runs the full gate and owns the commit.

## 2026-12-09 — item 1 status

- **Built:** `terminal/ansi.rs`, `terminal/session.rs`, `terminal/mod.rs`, portable-pty/base64 deps,
  `AppState.terminal`, six routes, SSE raw output, ANSI-stripped digest (5/25 lines, 1,200 chars).
- **Gate attempt:** `cargo test -p fnscope-server --lib terminal` → 8/10. Digest cap kept the oldest
  lines instead of the newest; command-shell input did not reach the child (`cat`/`echo` silent).
- **Why:** raw portable-pty probe works, so the defect is in the session layer. The cap must prefer
  the newest lines.
- **Handoff:** implementation worker `ses_da4545fb8ffeWDQhtRNHuyNNAI` owns the defect; the UI scout
  was re-routed to `ses_da4538561ffecpYBj8wHvMmVDX`. No commits yet.

## 2026-12-09 — scout returned (xterm/Cards map)

- **Used:** `subq-savant-1.4-free#max`. `beam-contributor` was blocked by its training policy and
  `muse-ember` is not available in this country; both failed before any work and are recorded as
  routing failures, not model grades.
- **Map:** Terminal header/body hooks, `uiState` keys/normalization, action catalog and bus, the
  assistant chip insertion point, App props, the new PTY routes, CSP (`worker-src 'none'`), and the
  build constraint (append xterm CSS after Tailwind).
- **Key risks:** hidden xterm tabs measure zero, SSE/tab teardown leaks, unnormalized uiState keys
  drop on reload, Cards scrollback must stay mounted, and Cards remains desktop-only.
- **Next:** when item 1 is green, dispatch the item-2 implementation with this map and the plan;
  then dispatch an independent reviewer for item 1 while item 2 builds.

## 2026-12-09 — model routing correction

- Operator instruction: use `opencode/deepseek-v4.1-flash-free` for subagents and leave SubQ out.
- The catalog confirms `opencode/deepseek-v4.1-flash-free` is active with low/high/max variants.
- Critic was re-routed from `iceman-contributor-free` (blocked by the training policy) to
  `deepseek-v4.1-flash-free#max`.
- No new job goes to SubQ. The one in-flight PTY-fix worker is allowed to report; any follow-up is
  re-issued on DeepSeek Free.

## 2026-12-09 — critic findings (DeepSeek Free)

- **Verdict:** plan not executable as written. Five corrections accepted:
  1. PTY routes must be loopback-only (Host guard allows any IP when bound to `0.0.0.0`).
  2. `AwaitingInput` was never set and would serialize as `awaitinginput`; store `command`, return
     digest/duration from the output route, and kill the process group.
  3. Contract §26 was cited but absent; added. Item 3's `terminal.send/read` needs a separate
     additive §27 before its commit.
  4. Default tab must be PTY (manual typing/`vim`/`ssh`), and agent runs must not steal focus.
  5. The plan contained an absolute source path; replaced. Culture is green after the edit.
- **Action:** plan and contract corrected here; residual code fixes go to a DeepSeek Free worker
  after the in-flight SubQ report.

## 2026-12-09 — implementation re-routed to DeepSeek Free

- Operator: SubQ is too slow; use DeepSeek.
- Isolated a fresh worktree `pty-sessions-ds` from `origin/main` (57b4071), applied the current
  uncommitted PTY patch and copied the terminal module/docs. The old SubQ worktree is abandoned and
  will be removed after its stop report; no further SubQ jobs.
- Worker `ses_da43ef75fffehIm4xq8Nvi9yhA` (`deepseek-v4.1-flash-free#max`) owns the residual fixes:
  CRLF `clean_lines`, newest-line digest cap, loopback guard, `awaiting_input`/command/digest fields,
  process-group teardown, and all terminal tests.
- No commit until the worker reports and the orchestrator runs the full gate.

## 2026-12-09 — item 1 review (DeepSeek Free): PASS WITH FIXES

- `done.send` → `send_replace` so an early exit is not lost before `wait_done`.
- Reader EOF joins the exit before `mark_exited`; otherwise the last bytes can miss the digest and
  SSE can report `exited` before output.
- SSE has an initial status snapshot and an explicit `gap` event on broadcast lag.
- Route tests and a real `cwd` 400 were added; the user-shell test writes `\r` and asserts output.
- Fix worker `ses_da41fd25bffe144QkU9vKFijQP` (DeepSeek Free) closed these; item 2 continued in its
  own worktree.

## 2026-12-09 — item 1 committed; item 2 dispatched

- **Item 1:** `d13c9d6` plus the race fix `27401b3` on `feat/pty-sessions`.
  Full gate after the fix: 533 Rust tests, 86 UI, `UI_CHECK_OK (127)`, `CULTURE_OK`, `FMT_OK`.
  Real smoke: command digest `exit 0 · 51 ms`, user shell echo, 204 deletes, 403 on `0.0.0.0`.
- **Item 2:** worktree `terminal-tabs`, branch `feat/terminal-tabs`; worker
  `ses_da42b3b8bffe2bnHUM9kdrlalV` on `deepseek-v4.1-flash-free#max`. Owns the xterm UI only.
- **Review:** item 1 source review by `deepseek-v4.1-flash-free#max`, session
  `ses_da42a3a01ffeinQRQ9wFeInSSh`.
- **Known:** SSE live-only (UI seeds from output tail); Windows teardown compile-only.

## 2026-12-09 — item 3 review (paid DeepSeek): PASS WITH FIXES

- Show Terminal must not focus xterm; the current `active` effect always focuses.
- Sessions created while the panel is open are absent from `ptySessions`, so Show Terminal selects
  the wrong tab; refresh/merge on programmatic selection.
- Handler-level tests for create+poll/exit/timeout/read clamp/send and takeover lifecycle are missing;
  the current tests are catalog/pure helpers only.
- Takeover fires once per mount, so later send prompts cannot be cancelled; report on each real key.
- Chip rendering returns digest **or** tail; contract §27 says digest then tail.
- Fix queue: wait for item 2 fixes, commit/rebase, then paid DeepSeek fixes item 3 and reruns the gate.

## 2026-12-09 - paid DeepSeek-only subagent mandate

- Operator instruction: every subagent must use `opencode-go/deepseek-v4.1-flash` (the paid model);
  free DeepSeek is exhausted and no other model is allowed.
- SubQ, Hy4 Flash, MiniMax M3.1 Flash and flint sessions were stopped; item-3 completion and fixes
  ran on paid DeepSeek V4 Flash.
- Explicit operator exception to the orchestrator's "do not inherit the orchestrator model" default;
  re-confirm for future runs.
- Free-quota failures are not model grades: DeepSeek Free and MiMo hit the provider usage limit
  before work and are not marked avoid on task quality.

## 2026-12-09 - 0.14.0 Windows terminal hotfix

- Operator, from the installed 0.14.0 desktop build: Cards reports `command ... not allowed by ACL`;
  PowerShell tabs open but show nothing or ignore input, intermittently.
- Root cause 1: the Tauri capability allowlist never gained `terminal_start`, `terminal_poll` and
  `terminal_cancel`, which the streaming Cards runner calls. Fixed in
  `apps/desktop/src-tauri/permissions/app.toml`; `scripts/check-desktop-acl.mjs` now cross-checks
  every `desktopInvoke` name with the Rust command list and the allowlist, and CI runs it.
- Root cause 2: portable-pty 0.9.0 creates ConPTY with `PSEUDOCONSOLE_INHERIT_CURSOR`; ConPTY
  emits `ESC[6n` at startup and blocks the child until the host answers. Fixed by writing
  `ESC[1;1R` before the spawn. Verified on Windows build 26300 with a real prompt, real keystrokes
  (`1+1` -> `2`), and an agent command (`exit 0`, 1462 ms).
- References: wezterm#6783, turborepo#11816. No version bump or tag in this commit.
