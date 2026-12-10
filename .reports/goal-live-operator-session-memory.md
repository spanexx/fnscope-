# Goal — floating Live Operator HUD + 50K session memory

Source specs (read in full before any edit):

- `Downloads/floating_live_operator_hud_specification.md`
- `Downloads/50k_cache_ordered_session_memory_recall_specification.md`

## Outcome (observable)

1. **HUD**: a persisted status-bar toggle shows a draggable circular Live Operator icon; clicking
   it opens a compact 3-control bar (input, mic, speaker, one expand `↗`). Replies appear as clean
   floating text with action chips and Allow/Cancel, auto-dismiss, and reuse the exact drawer
   conversation, ActionBus, vision gate, and VoicePlugin. No backend change.
2. **Session archive**: every assistant turn for a scope persists in additive SQLite tables with a
   monotonic `m<N>` sequence, survives reload, and is returned by
   `GET /api/assistant/session?scopeId=...`.
3. **50K cache-ordered prompt**: system + culture/index first, 20K hot window, 15K recall slot,
   dynamic tail last; 16K/50K/100K ceilings; old action JSON/images stripped from the hot window.
4. **Proactive hints + recall**: up to 5 one-line hints outside the hot window; `session.recall`
   supports ids+radius, range, query, includeActions, and an invisible max-2-round loop.
5. **UI hydration**: reload restores messages and `awaiting_confirmation` chips; each message shows
   `#m<N>` and inserts `@m<N>`; settings expose ceiling/compaction; Clear Working Focus; HUD `↗`
   opens the drawer at the active `m<N>`.

## Evidence

- Rust: `cargo fmt --all -- --check`, `cargo test --workspace`; new unit tests for store monotonic
  ids/status/scope isolation, budget/cache order, hints dedupe, recall shapes/round guard.
- UI: `npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
  `bash scripts/check-culture.sh`.
- Real server smoke: create a scope, ask twice, reload, assert `m1/m2`, hints, recall, reset.
- Browser smoke for HUD drag/clamp/toggle/shared drawer, zero console errors; screenshots under
  `.reports/live-operator-session-memory/`.
- Stack: `gh stack view --short` shows five layers with correct bases; every layer green.

## Scope

In: UI HUD; additive store schema 8; assistant session GET/reset routes; assistant prompt builder,
index, hints, recall; AI settings fields; drawer/HUD hydration.

Out: no new UI action verbs, no changes to `FnGraph`, no version bump/tag/merge, no installer
rebuild, no change to terminal/voice/vision providers beyond consuming their existing APIs.

## Authority

Decisions inside the specs are delegated. Recorded here or in the pack GRILL. Stop only for a
locked-contract contradiction beyond the supplied spec, a destructive action, or the merge gate.

## Budget

Five layers, max two fix rounds per layer. A red gate stops the stack; record the real output.
No merge, push of `main`, release, or tag in this run.

## Route

- HUD → feature-pipeline (UI-only), bottom layer.
- Archive → feature-pipeline backend, layer 2.
- Prompt builder/index/hints → feature-pipeline backend, layer 3.
- Recall → feature-pipeline backend, layer 4.
- Hydration/settings/HUD expand → surgical UI layer, top.

## Stack

1. `feat/live-operator-hud` ← `main`
2. `feat/session-archive` ← `feat/live-operator-hud`
3. `feat/session-prompt-builder` ← `feat/session-archive`
4. `feat/session-recall` ← `feat/session-prompt-builder`
5. `feat/session-ui` ← `feat/session-recall`

## Decisions (with why)

- **Single chain, HUD bottom.** The session UI layer must expand the HUD at the active `m<N>`; a
  separate parallel stack would force a late rebase. Alternative rejected: HUD as an independent
  PR off `main`.
- **Worktrees via `git worktree add`.** The global `agent-worktree` CLI is not installed; this is
  the repo's documented worktree practice and the closest equivalent. Recorded exception.
- **Model policy: every child uses `opencode-go/deepseek-v4.1-flash` (variant #high/#max).**
  Operator mandate from the prior run; the free roster in `.orchestrator/profile.md` is stale.
  Recorded exception to the orchestrator default.
- **Share assistant state, do not duplicate it.** Extract the existing conversation/action/voice
  runtime behind one shared hook/provider; the drawer and HUD consume it. Alternative rejected:
  a second `askAssistant` loop in the HUD, which would fork history and confirmations.
- **Session tables are additive, store schema 8.** `FnGraph` and existing tables untouched; a
  re-scan must not drop sessions.
- **One active session per scope; reset archives rather than deletes.** Keeps 100% history for
  recall while Clear Working Focus starts a clean culture/hot window.
- **Token budget uses a deterministic `chars/4` estimate.** No tokenizer dependency; conservative
  and testable; the spec's budgets are approximate.
- **Recall is server-internal, not a UI verb.** The model emits `session.recall`; the server
  resolves it and re-invokes the model, so the ActionBus contract is unchanged.
- **HUD speaker preference persists (`liveOperatorSpeakReplies`), default true.** The spec asks
  for a toggle; persistence matches the other HUD settings.
- **HUD drag/click threshold 4px.** Below it a pointer gesture is a click; above it a drag, so a
  small hand tremor does not collapse the bar. Alternative rejected: separate drag handles.

## Ledger

- 2026-12-09: goal opened; worktree `feat-live-operator-hud` from `main` `9f64804`; two paid
  DeepSeek scouts dispatched for UI/backend maps. Next: GRILL/PRD/IMPL for the HUD, then worker.
- 2026-12-09: HUD pack locked (GRILL/PRD/IMPL) and implementation dispatched to
  `opencode-go/deepseek-v4.1-flash#high`. HUD uses one extracted `AssistantProvider`; no backend
  change. `uiState` gains enabled/position/speak; status-bar toggle; draggable icon/pill; floating
  reply/chips; one `↗`.
- 2026-12-09: session-memory pack drafted (GRILL/PRD/IMPL in temp, to land in
  `feat/session-archive`). Decisions: one session per scope; Clear Working Focus advances
  `focus_seq` and clears culture instead of deleting; cache order maps to
  `(system, history, prompt)` where system has static+culture, history has hot window+recall, and
  prompt has anchor+hints+terminal+question; `chars/4` token estimate; recall is server-internal
  and removed from UI actions; max two recall rounds; store schema 8; additive `ai_settings`
  fields.
- Next: review/commit HUD, rebase gate, then create `feat/session-archive` and dispatch the store +
  persistence worker.


- 2026-12-10: layer 2 committed `e382f47` on `feat/session-archive`, rebased onto the HUD head,
  PR #24. Store schema 8 + ask persistence + session GET/reset routes. Full Rust gate: 546 test
  functions, exit 0; `CULTURE_OK`. The WSL `/tmp` tmpfs is 1.9 GB and can fill with the Rust
  runner's target; the gate now sets `TMPDIR` on C:.
- 2026-12-10: layer 3 dispatched to `opencode-go/deepseek-v4.1-flash#high`: AI settings, deterministic
  culture index, hints, 50K cache-ordered builder, archive-driven history, optional terminal digest.
  Worktree `feat-session-prompt-builder`, target `target-session-prompt`.
- 2026-12-10: layer 3 committed `b62297a`, PR #25. Full Rust gate 568 tests, `CULTURE_OK`. Scoped
  session settings routes; global AI save no longer mutates a project; builder uses 2K static +
  3K culture / 20K hot / 15K recall with 16K/50K/100K ceilings.
- 2026-12-10: layer 4 dispatched: `session.recall` store lookup, parser, two-round invisible loop.
  Worktree `feat-session-recall`, target `target-session-recall`.
- 2026-12-10: layer 4 committed `d93767f`, PR #26. Full Rust gate 578 tests, `CULTURE_OK`. Recall
  supports ids+radius/ranges/query/includeActions, is server-internal, and caps at two rounds.
- 2026-12-10: layer 5 dispatched: session hydration, `@m<N>` insert, `awaiting_confirmation` chip
  restore, scoped settings UI, Clear Working Focus, HUD expand highlight. Worktree `feat-session-ui`.
  Browser evidence will use headless Chrome/CDP because the in-app browser tool is no longer
  available.
- 2026-12-10: layer 5 committed `2a4199e`, PR #27; stack #28 registered with #23–#27 and correct
  bases. Final tree: 578 Rust tests, 113 UI tests, `UI_CHECK_OK (136)`, `CULTURE_OK`. Browser:
  m1–m4 hydration, done + restored consent chips, `@m1`, HUD `↗` highlight, 16K/LLM to `ai.json`
  and the session route, Clear Working Focus leaves 4 messages with `focusSeq=4`, zero console
  errors. Cross-layer fix: scoped hydration/polling gates on `compatibility`, not the `default` id.
  All five PRs CLEAN. No merge, tag, release or installer change.

