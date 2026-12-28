# Goal — browser-lane polish of discovery fixes (recursive improvement)

Date: 2026-12-28
Base: merged `main` at `83bdc36` (`#99`, `#100`, `#102`)
Worktree/branch: isolated `discovery-browser-polish` / `fix/discovery-browser-polish`
PR: #103 (open on `main`; human merge gate)

## HKCs (hard known checks)

1. **Goal/skill adoption ownership**
   - Adopting an existing `.agents/goals/GOAL.md` and `.agents/skills/*/SKILL.md` leaves their
     bytes unchanged, creates no `.fnscope-owner` marker, and clearing the active goal or
     deleting an adopted skill preserves the user file/folder.
   - The Goal workspace shows the adopted active goal (title, intent, constraints) and Skills tab
     lists the adopted skill; user-owned `builtin-default/SKILL.md` is not overwritten.
2. **Watcher loop breaker**
   - A watcher auto-continue final does not trigger a follow-up watcher wake: three model calls
     (main, watcher verdict, auto-continue), four transcript messages, no countdown, streak 1.
   - Info-only findings never stage a prompt; a manual check on a project with only an info note
     shows Complete with no nextPrompt.
   - Re-worded prompts with the same unresolved finding set still halt with
     `watcher-no-progress`, no auto-continue, and a halt stop notice.
3. **Codegen preset truthfulness**
   - New project dialog states stack values are metadata and no app scaffold/dependency install
     happens; the TS + NestJS + Prisma preset stores `PostgreSQL + Prisma`.
   - Generate Code dialog shows framework-neutral/no-scaffold copy and plans
     `prisma/schema.prisma` for that preset.
4. **Cleanliness**
   - Fresh tab has clean console; server/DOM/API agree; no scratch files in worktree.

## Findings (browser lane round 1)

1. **P1 — adopted canonical GOAL.md claimed and deleted.** Adopting a user GOAL.md whose text
   matched the canonical rendering caused `list_goals` sync to create `.agents/goals/.fnscope-owner`;
   clearing active goal then deleted the user's file (confirmed in browser: PUT goal-state `""` ->
   file missing). Root cause: equality branches in `goal_file_helpers::write_goal_file` and
   `skill_helpers::write_skill_file_with` marked files owned without an existing marker.
   Fix: only refresh markers when already owned or when fnscope actually writes/takes over.
2. **P2 — model nudge with only info findings still staged a prompt.** Deterministic verdict was
   gated, but `combine_verdict` kept a model `nudge`/`continue` when all merged findings were info.
   Fix: downgrade to `complete`, clear `nextPrompt`, use the no-actionable rationale.
3. **P2 — internal brake findings polluted the no-progress fingerprint.** A prior
   `watcher-no-progress` row made the next identical-finding run look changed.
   Fix: exclude internal watcher sentinel keys from the fingerprint.
4. **P1 — explicit delete of an adopted skill/goal resurrected on reload.** Deleting the adopted
   skill removed the DB row and preserved the folder, then `list_skills` immediately re-adopted
   it (toast said deleted but the row stayed); deleting the sole adopted goal would similarly
   re-adopt from the preserved GOAL.md. Fix: `.fnscope-ignored` content-digest marker written on
   explicit delete of an unowned file; adoption skips matching dismissed files, and an edited
   file (new digest) is adopted again; writing/taking over clears the marker. Tests cover both
   goal and skill delete/re-adopt-on-edit.
5. **P2 — partial watcher PUT reset mode.** `PUT /api/watchers/{id}` with only
   `countdownSeconds` called `watcher_mode(None)` -> `nudge` and passed `Some("nudge")` to the
   store, silently changing an `auto_continue` watcher to `nudge` (observed in browser API call).
   Fix: pass `None` when mode is absent; explicit mode still updates. Test covers partial update
   preserving mode and explicit mode change.
6. **P2 (follow-up, not changed here) — scope id changed after New Project creation.** Starting
   from `fnscope open <dir>` (scope id `default`), creating a project refreshed scopes to
   `project-<hash>` ids, orphaning watcher scope state/findings keyed by `default`. This predates
   the discovery stack and touches `workspace.rs` (at its modularity debt ceiling); recorded as a
   follow-up rather than bundled into this polish slice.

## Browser lane round 2 (final code)

Fresh temp project (`/tmp/fnscope-browser-polish/project`), fresh DB, isolated local target
(`discovery-browser-polish/target`; shared target was racing another agent's build), fresh tab.

- **Adoption/ownership:** goal intent + constraints rendered in Goal workspace; skills list
  includes adopted `domain-first`; user `builtin-default/SKILL.md` untouched; no `.fnscope-owner`
  marker on adopted goal/skill; PUT `goal-state {activeGoalId:""}` leaves GOAL.md byte-identical.
- **Explicit delete:** Skills tab Delete skill -> toast `Skill deleted.`, row gone from DOM/API,
  `.agents/skills/domain-first/SKILL.md` kept with `.fnscope-ignored`; Goal Delete -> toast
  `Goal deleted.`, goals API `[]`, DOM empty state, GOAL.md kept with `.fnscope-ignored`; neither
  reappears on reload (store tests also prove re-adopt after user edit changes digest).
- **Watcher partial PUT + loop:** create auto_continue watcher then
  `PUT /api/watchers/{id} {"countdownSeconds":5}` leaves `mode: "auto_continue"`; human prompt ->
  main reply, watcher continue, auto-continue reply; mock calls `3`; no follow-up wake; watcher
  streak `1`, countdown/stop null; mock calls list matches main + watcher + no-function-selected
  auto turn; console errors `[]`.
- **Watcher no-progress reworded prompts:** stale finding mock returns same `stale-warn` key with
  different `nextPrompt` variants. First human turn auto-continues (calls 3); second human turn
  halts: finding `watcher-no-progress|error`, `stale-warn|warn`, `graph-unreviewed|info`; no
  `watcher-repeated-prompt`; `lastFinding` contains "same findings"; stop `halt`; countdown null;
  sticker `data-watcher-sticker-tone="err"`; total mock calls `5`; console errors `[]`.
- **Watcher info-only model nudge:** mock returns nudge with only an `info` finding; manual Run
  check shows `COMPLETE` / `No actionable findings; 2 note(s) worth a look.`, last-manual-run
  card has no NEXT PROMPT, findings are `annotations-active|info` + `graph-unreviewed|info`,
  stop cleared; console errors `[]`.
- **Codegen preset (round 1, unchanged UI):** New project dialog metadata/no-scaffold copy;
  TS + NestJS + Prisma preset stored `PostgreSQL + Prisma`; Generate dialog shows
  framework-neutral copy and plan `prisma/schema.prisma`; browser console clean.

## Critics (read-only, inherited current session model)

- **Behavior & Experience critic: PASS.** Runtime probes: health 200 (`ui_hash=a1b192ec80d3eac0`),
  goals/skills/watchers/findings GETs consistent, invalid `PUT watchers/{id} {"mode":"bogus"}` ->
  400 with state unchanged, filesystem markers match ownership rules. P0/P1: none. P2s: contract
  omitted internal sentinel exclusion (fixed), info-only model nudge with empty findings is
  intentionally preserved by existing test, multi-goal delete takeover is pre-existing edge,
  ensure `tests_verdict.rs` staged.
- **Reliability & Edge Cases critic: PASS.** Runtime probes: health/scopes/watchers/findings,
  invalid mode 400 + `updatedAt`/mode unchanged, live server confirmed worktree binary, marker
  files/digests verified read-only. P0/P1: none. P2s: blank mode reset `nudge` (fixed: blank
  update now 400 + test), non-slug adopted skill folder bypassed `.fnscope-ignored` on
  delete/rename (fixed: `skill_disk_slugs` covers raw folder + test), multi-goal delete takeover
  (pre-existing, noted), rename old unowned folder (covered by raw-folder dismissal).
- Follow-up P2 (D-104): scope id shift from `default` to `project-<hash>` after New Project on a
  CLI single-store server; `workspace.rs` is at its debt ceiling and behavior predates this stack.
- Surfaces from PR head `0914c2f`: WSL CLI rebuilt/reinstalled; Desktop workflow run
  `52306908659` succeeded; Windows CLI and NSIS desktop installer installed (exit 0) and app
  relaunched; `scripts/check-surfaces.sh` -> `SURFACES_OK` on UI sources `a1b192ec80d3eac0`;
  browser lane processes and temp files cleaned.

## Gate notes

- First shared-target (`/mnt/c/.../target`) server test run segfaulted while another agent was
  building; switched this worktree to an isolated local target (`discovery-browser-polish/target`).
- First full workspace run on the isolated target: 521 passed, 1 failed —
  `runner::python::tests::timeout_terminates_the_worker` reported Preflight instead of Execution.
  Targeted rerun `cargo test -p fnscope-server --lib runner::python::tests::timeout_terminates_the_worker -- --test-threads=1`
  passed (1 passed); full workspace gate rerunning.
