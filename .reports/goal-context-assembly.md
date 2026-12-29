# Goal: unified assistant context assembly (zero duplicates, zero silent loss)

Contract:
- Outcome: every assistant turn is assembled once by a typed assembler in
  `assistant_context`; overlapping context is deduplicated line-for-line across
  all channels; no context is silently clipped (overflow is written to a capped
  temp spill file named in the prompt); summary and UI "Context sent:" report
  duplicates, inline omissions and the spill; stale `include` / `agentFocus` state
  is cleared. Builtin agent, OpenCode, external engines and the legacy prompt see
  the same context.
- Acceptance evidence:
  1. `docs/features/context-assembly/{GRILL-context-assembly.txt,
     PRD-TRD-context-assembly.md, IMPL-context-assembly.md,
     VERIFY-context-assembly.md}` exist; GRILL is Locked; drift D-105 and contract
     §60 are recorded.
  2. `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1`,
     `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`,
     `node --test ui/scripts/test-lib.mjs`, `bash scripts/check-culture.sh`,
     `bash scripts/check-modularity.sh`, `bash scripts/check-surfaces.sh`
     (`SURFACES_OK`) pass.
  3. Tests prove quote/source/file/target/boundary/snapshot/goal-pointer dedupe,
     the 40,000-char priority budget, spill file + header, spill cap eviction,
     summary fields, UI summary line and include/agentFocus clearing.
  4. Browser lane run, or marked PENDING with the concrete reason.
- Scope:
  - May change: `crates/fnscope-server/src/assistant_context/**`,
    `crates/fnscope-server/src/{assistant.rs,lib.rs,workspace.rs?}`,
    `crates/fnscope-server/src/agent/model.rs`, `crates/fnscope-agent/src/spill.rs`,
    `ui/src/assistant/**`, `ui/dist/**`, `docs/**`, `.reports/**`, `scripts/**`
    only if a gate needs it.
  - Must not change: store schema, target kinds, `MAX_CONTEXT_REFS = 4`,
    question limit, unrelated untracked files in the main checkout, other packs'
    locked decisions beyond the recorded D-105 supersession.
  - Work only in worktree `context-assembly` on branch `feature/context-assembly`
    stacked on `refactor/assistant-context` (PR #110); main stays untouched.
- Authority: delegated by Victor on 2026-12-28 for the remaining design choices
  inside this scope ("Proceed with all findings from your audit, with these
  specific requirements and decisions"). Project process: AGENTS.md says the
  orchestrator runs gates and commits; PR review/merge stays with the user.
- Budget: one feature pack, one worktree, one PR.
- Stop conditions: all acceptance evidence green (browser lane either run or
  explicitly PENDING), or a genuine scope/contract conflict.

Process: goal skill read from `Desktop/shared/.agents/skills/goal` (not Hermes);
fnscope feature pipeline (GRILL -> PRD-TRD -> IMPL -> VERIFY), blackbox modularity
(`docs/concepts/modularity.md`), gates from AGENTS.md.

## Decisions

- D1 [agent decision] Orphaned smoke server killed before the pack (port 4322
  free) and the Desktop/shared goal skill read first. WHY: user instructions 1
  and 6. Source: user message 2026-12-28.
- D2 [agent decision] One assembler in `assistant_context` owns sections, dedupe,
  budget, spill and summary; `lib.rs` only validates/archives/calls it. WHY: user
  directives 1-3. Source: GRILL decision 2.
- D3 [agent decision] Spill retention is the capped shared spill root (64 MiB,
  oldest-first eviction outside the current scope) plus existing cleanups. WHY:
  agent must re-read during/after the turn. Source: GRILL retention decision.
- D4 [agent decision] Quotes are typed (`quotedRanges`) and deduped only against
  identical line text; source blocks keep verbatim code and quotes become range
  references when covered. WHY: no lost unsaved edits; code stays intact. Source:
  GRILL quote decision.
- D5 [agent decision] All builder text clippers are removed; protocol limits stay.
  WHY: "never silently lose context". Source: GRILL builder-clipper decision.
- D6 [agent decision] Summary gains deduped/omittedInline/spilled and
  sourceTruncated reflects inline spill; UI "Context sent:" shows them. WHY:
  directive 3. Source: GRILL summary decision.
- D7 [agent decision] State hygiene clears include on send/selection/explicit
  target and clears agentFocus on a different selected function; focus line
  wording is honest and skipped when the snapshot already carries the target.
  WHY: stale context. Source: GRILL hygiene decision.

## Iterations

### 1 — 2026-12-28T20:33
Action: Killed stray server PID 180152 (port 4322 free); read
`Desktop/shared/.agents/skills/goal` and fnscope culture docs; created worktree
`context-assembly` on `feature/context-assembly` from
`refactor/assistant-context`; wrote GRILL/PRD-TRD/IMPL pack, drift D-105 (Open)
and this ledger.
Verification: pending
Verdict: pass (setup)
Next: baseline test, implement spill cap, sections/budget/assemble, builder and
lib.rs refactor, UI, tests, gates.

### 2 — 2026-12-28T21:30 (resume from handoff)
Action: Resumed checkpoint. Found `refs/annotations.rs` still truncates the
all-open annotation list at 25 (`ANNOTATION_CONTEXT_LIMIT`), contradicting the
locked GRILL decision that the annotation-list (25) clipper is removed; will
remove the cap and update the old bound-asserting test to assert complete
listing. Next: split `assemble.rs` (724 lines > 450 cap) into quotes/screen/
breadcrumbs/goal_pointer modules, finish UI, add tests, docs, gates.
Verification: pending
Verdict: fail (open gap found before new work)
Failure class: contract-vs-code drift in builder clipper removal
Pivot: implement the locked clipper removal instead of keeping the old test.
Next: split assemble.rs + remove annotation cap.

### 3 — 2026-12-28T21:45
Action: Removed the annotation-list cap; split `assemble.rs` into `quotes.rs`,
`screen.rs`, `breadcrumbs.rs`, `goal_pointer.rs` and later `ref_sections.rs`;
fixed extra project-target dedupe and file-boundary internal-symbol skipping;
added a prefix-aware `parse_active_context`; fixed `budget::apply` to record
`inline_chars` when everything fits (so `sourceTruncated` is false); added the
full UI changes (typed `quotedRanges`, `toQuotedRanges`, focus/summary helpers,
`assistantFocusText`, include/agentFocus hygiene, context header without
`visibleBlockIds`) and 28 assembler/budget/file tests plus 2 route integration
tests (part23).
Verification: `cargo fmt --all -- --check` -> FMT_OK; `cargo test -p fnscope-server --lib assistant_context -- --test-threads=1` -> 28 passed; `cargo test -p fnscope-server --lib part23` -> 2 passed; `cargo test -p fnscope-agent --lib spill` -> 8 passed; `node scripts/check-ui.mjs` -> UI_CHECK_OK (252 source files); `node --test scripts/test-lib.mjs` -> 244 passed 0 failed; `bash scripts/check-modularity.sh` -> MODULARITY_OK (678 files, 60 debt entries); `bash scripts/check-culture.sh` -> CULTURE_OK.
Verdict: pass (scoped)
Failure class: none after fixes (budget fits/sourceTruncated and annotation cap were caught locally)
Pivot: none.
Next: browser lane, full workspace test, surfaces, critics, commit/PR.

### 4 — 2026-12-28T22:05
Action: Browser lane round 1 (`http://127.0.0.1:4315`, fresh DB + mock LLM) showed the active context stayed as `active context (unstructured)` because the composer sends `Active context: {json}` with a prefix while `screen.rs` only parsed raw JSON. Fixed `parse_active_context` to strip the optional prefix; added the prefixed shape to the snapshot test; rebuilt UI/server and reran with fresh DB.
Verification: browser round 2 title: "Context sent: selected source (trimmed) · 0 callers · 0 callees · 2 steps · 6 deduped · 4 spilled → context-s2.md" with Deduped/Omitted inline/Spill file lines, quote chip cleared after send, POST `/api/scopes/default/assistant` 200, response summary `spilled` path readable and `/tmp/fnscope-spill/s2/context-s2.md` present; captured request body (fetch wrapper): quotedRanges length 1, focus null, activeContext keys without visibleBlockIds; console errors [].
Verdict: fail -> fixed, then pass.
Failure class: real-UI activeContext shape not matched by server collapse parser.
Pivot: prefix-aware JSON parse instead of changing the UI header text.
Next: full workspace test, surfaces, critics, commit/PR.

### 5 — 2026-12-28T22:50
Action: Full workspace test passed after pinning the documented `FNSCOPE_PYTHON` override and isolating the nested cargo check with `--target-dir`: 1148 passed, 0 failed (server lib 554). Ran three read-only live-probe critics (Behavior PASS, Metrics PASS, Reliability FAIL). Fixed the P1: quoted line-number overflow panicked (`start_line + offset`); validated quote ranges (`start_line.checked_add`), saturating line arithmetic, required `text`, rejected empty quote path (400), added route + unit regression tests. Fixed actionable P2s: duplicate identical contextRefs now reported in `deduped`; archived spill filename is `context-<seq>.md` per GRILL/PRD; spill cap enforcement serialized with a mutex; scope-only summaries show the disclosure via `hasContextDisclosure` (callers/steps/deduped/omittedInline/spilled). Accepted/documented P2 limits: declaration-line quotes from scanner source stripped of `export`/indent do not dedupe (strict locked text identity, parser out of scope), function focus survives selection moving to project in the literal reading of GRILL, spill-write-failure compact line omits count (title lists omitted), project-forget only removes registered scope folders (startup/24h + 64 MiB cap + shutdown still clean context spills).
Verification: pending (post-fix UI build/test + full workspace rerun + browser final).
Verdict: fail -> fixed P1; pending verification.
Failure class: adversarial quote line-number overflow + contract gaps found by critics.
Pivot: validate quotes before arithmetic; report duplicate refs; align filename/contract; widen disclosure visibility.
Next: rerun full tests, final browser lane, surfaces, commit/PR.

### 6 — 2026-12-28T23:20
Action: Re-ran full workspace tests after post-critic fixes: `cargo fmt --all -- --check` FMT_OK; `cargo test --workspace` 1151 passed, 0 failed (server lib 557); filtered `assistant_context` 31 passed, `part23` 3 passed, `fnscope-agent spill` 8 passed. UI rebuilt with stamp `f8b28d7c0e6e12ec`, `UI_CHECK_OK (252 source files)`, 244 UI tests passed. Final browser lane round: scope-only turn shows the disclosure badge (`6 deduped`), function turn with 45,000-char quote shows `Context sent: ... 6 deduped · 4 spilled → context-4.md` and spill file `/tmp/fnscope-spill/s4/context-4.md` (47,861 chars, 63 lines), console errors []. `check-modularity.sh` MODULARITY_OK, `check-culture.sh` CULTURE_OK. Committed c08ceb7 on `feature/context-assembly`, pushed branch, started Desktop workflow run 52398692364 for Windows CLI + Tauri artifacts, and started WSL CLI release install.
Verification: local gates green; surfaces pending CI artifacts.
Verdict: pass (local)
Failure class: none
Pivot: none.
Next: install surfaces, check-surfaces SURFACES_OK, open PR, final docs, remove worktree.

### 7 — 2026-12-28T23:35
Action: Desktop workflow 52398692364 succeeded; downloaded `cli-windows-x64` and `desktop-windows-x64`, installed Windows CLI via `scripts/install-windows-cli.sh` and Tauri NSIS setup with `/S`; WSL CLI release install finished. `bash scripts/check-surfaces.sh` -> `SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources f8b28d7c0e6e12ec`. Opened PR #111 against `refactor/assistant-context` (PR #110 still open). Updated VERIFY/IMPL/ledger final evidence.
Verification: `bash scripts/check-surfaces.sh` -> SURFACES_OK; git push docs commit pending; merge PR #110 + #111 stays with user.
Verdict: pass
Failure class: none
Pivot: none.
Next: commit/push final docs, remove worktree, confirm no leftover servers/ports.
