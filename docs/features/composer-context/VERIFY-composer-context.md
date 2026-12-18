# VERIFY — Clean shared composer and explicit context targets

Pack: `composer-context` (Phase 0)
Date: 2026-12-18
Worktree branch: `feature/goal-concepts`
Feature commit: `f914ec2` (code + GRILL/PRD/IMPL/PLAN + drift D-53 + contract §47)

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (store 68, server 328 including 4 new `context_refs` tests; all other workspace suites green) |
| `npm --prefix ui test` | pass (179 tests, 2 new) |
| `npm --prefix ui run check` | `UI_CHECK_OK (165 source files)` |
| `bash ui/build.sh` | rebuilt `ui/dist` (stamp `cd5ecd768c924ca9`) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK` (browser, WSL CLI, Windows CLI, Tauri desktop all at UI sources `cd5ecd768c924ca9`) |

## Phase 0 follow-up gates (2026-12-18)

After the user tested Phase 0: focus-filtered `@` picker, per-skill slash commands
(`/teach`, `/builtin-default`), name-based skill folders (`teach/`, legacy id folder
removed), and file excerpt cap note. Focused test rerun: `store skills_are_materialized...`
ok, `server context_refs` 4 ok, `goal_context` 2 ok, UI 179 passed, `UI_CHECK_OK (165
source files)`, build stamp `e2073c2df1a82beb`; browser verified focus footer changes and
`Skill teach` chip; workspace rerun green (one preexisting Node runtime timing test
passed on rerun; recorded in ledger).

## Server and API evidence

1. **50,000-character bound, explicit error (not clipped).**
   `assistant::tests::normalize_question_*` (in the workspace suite) proves the
   50,000 limit is accepted and 50,001 is rejected with
   `question is too long (...; limit 50000)`. Live `POST /api/scopes/project-.../assistant`
   with a 50,001-character question returned HTTP 400
   `{"ok":false,"error":"question is too long (50001 characters; limit 50000)"}`.
   No archive/model call happened because normalization runs first.
2. **Context refs contract.** Unit tests in `context_refs::tests`:
   - `resolves_schema_draft_goal_skill_function_and_file_targets` proves schema fields,
     draft steps/edges, goal, skill path, function, view, file and project resolve and
     include the `Mentioned context targets` block; unknown schema is a 400 error.
   - `dedupes_duplicate_targets_before_applying_the_four_target_limit` proves duplicate
     targets collapse before the cap and five unique targets fail with `at most 4`.
   - `rejects_traversal_and_deferred_type_targets` proves `../secret` is rejected and
     `type`/`model` return the Types / Models phase message.
   - `clips_resolved_context_to_the_shared_budget` proves a 12,000-character combined cap
     with the explicit `[context truncated at 12000 chars...]` marker.
   Live API checks: five refs -> HTTP 400 `at most 4 context targets are allowed per
   prompt`; unknown schema -> 400 `unknown context target: schema:sch_nope`; bad view ->
   400 `unknown context target: view:bogus`; type -> 400 `type context targets are not
   available until the Types / Models phase`.
3. **Request wiring.** `AssistantProvider` sends `contextRefs` camelCase, prefers explicit
   chips over automatic context, clears `fnId` when scope context plus targets are used,
   and restores a too-long prompt plus its explicit chips in the composer when the server
   rejects it. `ContextRef` is additive in `fnscope-model`; no store schema changes.

## Browser evidence (new WSL server, health `ui_hash: cd5ecd768c924ca9`)

The server runs on port 4310 with the demo project `Goal Walkthrough` (2 schemas: Room,
Reservation; 2 drafts; Node view). Facts were read live from the page.

1. **Shared clean composer / no 2,000-character cap.** Both `form[aria-label="Assistant
   composer"]` and `form[aria-label="Live Operator composer"]` contain a textarea with
   `maxlength = null`. Pasting 2,500 characters into the docked composer grew it from 44 px
   to 240 px with no counter; 42,000 characters showed `42,000 / 50,000`, height stayed
   capped at 240 px with `scrollHeight = 27775` and `overflow-y: auto`, and Send stayed
   enabled. Clearing returned the textarea to 44 px. The floating composer likewise grew
   from 44 px to 320 px and at 42,000 characters showed `42,000 / 50,000`,
   `scrollHeight = 18413`, `overflow-y: auto`.
2. **Docked composer resize persistence.** Dragging the `Resize assistant composer`
   separator up 90 px changed the textarea from 44 px to 134 px and wrote
   `assistantComposerHeight: 134`; after a full page reload the textarea opened at 134 px;
   double-click reset it to 44 px and stored `0` (automatic grow).
3. **`@` picker groups and focus.** In Node view, typing `@Ro` in the docked composer
   opened a picker containing the `In this view`, `Schemas` and `Goal & skills` groups
   with rows Project · Goal Walkthrough, Room (Schema · 3 fields), Book rooms for guests
   (Goal · revision 1 · active) and fnscope default planning skill. Selecting Room
   inserted `@Room `, attached the `Remove context Room` chip, and selected the Room
   schema card (`data-schema-id=sch_18f25750caf475400000` gained `border-accent`; the
   Reservation card was dimmed). In the Live Operator card the same `@Ro` picker opened
   through the body portal at `(599, 525)` size `398x210`, fully inside the 1072x886
   viewport, and selecting Room attached the chip and selected the same schema card.
4. **Slash commands.** In the docked composer: `/plan` showed `/plan` in the picker and
   Enter switched the Agent mode button to `Plan` (`aria-pressed="true"`) with the text
   cleared; `/goal` attached `Remove context Book rooms for guests`; `/clear` removed the
   explicit goal chip while the automatic `Focus Room` chip remained; `/build` returned
   Build mode; `/clear-focus` removed all chips including the automatic Focus chip.
5. **Live Operator card drag/resize + persistence.** On a 1072x886 viewport the expanded
   card first opened at 420x320 at `(588, 554)`. Dragging its header by `(-120, -70)`
   moved it to `(468, 484)` and persisted `liveOperatorCardPos: {x:468,y:484}`. The first
   synthetic resize probe failed because `setPointerCapture` was called on a non-active
   synthetic pointer; removed the unnecessary capture call (window listeners already
   handle outside moves), rebuilt/reinstalled/restarted, and retested. Dragging the corner
   separator by `(+100, +70)` grew the card from 420x320 to 520x390 and persisted
   `liveOperatorSize: {width:520,height:390}`; after a full page reload and reopening the
   card it was still 520x390 at `(468, 484)`.

## Follow-up after Phase 0 user test (2026-12-18)

Driver feedback: the `@` picker did not depend on focus; `/skill` attached only
the active skill and could not invoke `teach`; the created skill folder was
`skill-000...` instead of `teach`; and the user asked how much file content is sent.

Changes:
- `focusCandidates` in `AssistantProvider`: selected schema/draft/function and its
  relations, edges, file/callers/callees; Node view schemas/drafts; Map view
  functions; plus current view/project. Empty-query `@` shows only these with a
  footer hint; typing searches all project candidates.
- Slash skills: `/builtin-default` and `/teach` rows under Skills; `/skill` and
  `/skill teach` aliases match; selection attaches a visible `Skill · teach` chip.
- Skill folders: `skill_folder_slug` uses `builtin-default` or the lowercased
  custom name; store enforces unique names/slugs, renaming moves folders and
  legacy id-named folders are removed. Live `teach` created through the API
  materialized as `.agents/skills/teach/SKILL.md` (frontmatter `name: teach`).
- Context size: file target sends path + function list + first 4,000 characters
  with an explicit cap note when larger; function source is capped at 12,000;
  all explicit targets share the 12,000-character block. Full file contents are
  never sent.

Verification: targeted store test `skills_are_materialized_under_agent_skills_folder_and_cleaned_up`
(name folder, legacy cleanup, duplicate rejection, rename move, delete);
`context_refs` 4 tests; `goal_context` 2 tests; `npm --prefix ui test` 179 passed;
`npm --prefix ui run check` `UI_CHECK_OK (165 source files)`; UI build stamp
`e2073c2df1a82beb`. Browser on rebuilt WSL server (health `ui_hash:
e2073c2df1a82beb`): `@` in Node view with no selection showed only In this view
(Room, Reservation, two drafts, Node view, Project) and footer `Filtered to Node
view · type to search all context`; after choosing Room, `@` showed only Room,
Node view and Project with footer `Filtered to Room`. `/skill` listed
`/builtin-default` and `/teach`; `/teach` listed the teach skill; selecting it
showed chip text `Skill teach` and `Remove context teach`; `/skill` no longer
silently attaches active skill. Full workspace test and culture rerun below.

## Surface delivery (browser, WSL CLI, Windows CLI, Tauri desktop)

- Desktop workflow run `50356620402` on `feature/goal-concepts` completed `success`
  (`cli-windows-x64`, `desktop-linux-x64`, `desktop-windows-x64`, macOS artifacts).
- WSL CLI reinstalled from the tree with `cargo install --path crates/fnscope-cli
  --locked --force --root ~/.local`; live browser server restarted from it on port 4310 and
  `/api/health` reports `ok: true`, `version: 0.19.0`, `ui_hash: cd5ecd768c924ca9`,
  `configured: true`, `opencodeAvailable: true`. The browser tab was verified against this
  server above.
- Windows CLI refreshed via `scripts/install-windows-cli.sh` from artifact
  `cli-windows-x64` (`fnscope 0.19.0`, ui stamp `cd5ecd768c924ca9`).
- Tauri desktop NSIS bundle `fnscope_0.19.0_x64-setup.exe` from artifact
  `desktop-windows-x64` installed silently over the per-user install (exit 0) and the app
  reopened; its loopback health on port 62354 reports `ui_hash: cd5ecd768c924ca9`,
  `version: 0.19.0`, `ok: true`.
- `bash scripts/check-surfaces.sh` -> `SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri
  desktop all carry UI sources cd5ecd768c924ca9`.

## Live Operator checkpoint-panel fix (2026-12-18, drift D-62)

User feedback: the expanded Live Operator was a detached "caged container" with a header
drag handle and corner resize, and the single scrolling body let replies push the
composer out of reach; the composer should stay pinned at the bottom and resize vertically
from its own grip, and the surface should stay attached to the floating checkpoint.

Changes:
- `LiveOperatorHud`: detached card removed; the round checkpoint is the only drag anchor
  and click target. The expanded panel stays attached 8 px beside it (`left/right-[52px]`),
  bottom-aligned above the checkpoint or flipped below (`top-[52px]`) near the top; the
  upper reply/progress area is the only scrolling region and the shared composer is
  `shrink-0` at the bottom. No header drag handle or corner resize grip.
- `hud.ts`: `hudPanelLayout(icon, preferredWidth, viewport)` chooses the side with more
  room, clamps width to the available side (160 floor, preferred 420 / wide 560), flips
  below when under 220 px of room above and clamps `maxHeight` to the viewport margins.
  Removed `HudSize`, `HUD_CARD_*`, card fit/clamp/default helpers and old composer row
  helpers.
- `AssistantComposer`: the shared vertical resize grip (`w-14`, `cursor-ns-resize`) is
  available on the floating composer too and persists `liveOperatorComposerHeight`
  (0 = auto, 64..360); double-click resets to auto. Removed `cardSize`/`HudSize` props.
- `uiState`: removed `liveOperatorCardPos`, `liveOperatorSize`, `HudSize` and card clamp
  helpers; kept `assistantComposerHeight` and `liveOperatorComposerHeight`.
- `App`: removed obsolete `cardPosition`/`onCardPositionChange`/`size`/`onSizeChange`
  props from `LiveOperatorHud`.

Verification:
- `npm --prefix ui test` -> 181 passed, 0 failed (card layout tests replaced by
  `hudPanelLayout` side/flip/clamp cases and `liveOperatorComposerHeight` persistence +
  legacy-field-drop tests).
- `npm --prefix ui run check` -> `UI_CHECK_OK (173 source files)`.
- `bash ui/build.sh` -> dist rebuilt; WSL CLI reinstalled and browser server restarted on
  4310, `/api/health` `ui_hash: 5e2820cb4e43f2b1`, `version: 0.19.0`, `ok: true`.
- Browser on 1072x886, live `Goal Walkthrough` project (console errors: none):
  - Expanded panel attached right of the checkpoint at `(175,734)`: icon 44x44 at
    left 175, panel `(227,572)` 420px wide, 8 px gap, bottom-aligned at 778; class
    `bottom-0 left-[52px]`; `maxHeight: 766px`; composer form bottom 778 and textarea
    44px, i.e. pinned to the bottom edge of the panel/viewport.
  - Dragging the composer grip up 85 px changed the textarea from 44 to 129 px, wrote
    `liveOperatorComposerHeight: 129`; after a full reload and reopen the textarea was
    still 129 px. Double-click returned textarea 44 px and stored `0`. Stored state has
    no `liveOperatorCardPos`/`liveOperatorSize`.
  - Typing a 140-character prompt widened the panel to 560 px (`right: 787`) while
    keeping the 8 px attachment (`left 227 = icon right 219 + 8`); cleared afterwards.
  - Dragging the checkpoint by `(-60, -480)` moved icon and panel together to
    `(115,254)` / `(167,12)` keeping the 8 px gap and staying inside the viewport.
  - Dragging the checkpoint near the top to `(155,14)` flipped the panel below: class
    `top-[52px] left-[52px]`, panel top 66 = icon bottom 58 + 8, `maxHeight: 808px`.
  - Restored checkpoint to `(175,734)` and composer height `0`.

Surface delivery: workflow run `50392572160` on `feature/goal-concepts` completed
`success` (all five package jobs: Windows CLI, Windows x64, Linux x64, macOS Intel and
Apple Silicon; publish skipped). Windows CLI reinstalled via
`scripts/install-windows-cli.sh` from artifact `cli-windows-x64` (`fnscope 0.19.0`,
ui stamp `5e2820cb4e43f2b1`). Tauri NSIS bundle `fnscope_0.19.0_x64-setup.exe` from
artifact `desktop-windows-x64` installed silently over the per-user install and the
desktop app reopened; its loopback health on port 50434 reports
`ui_hash: 5e2820cb4e43f2b1`, `version: 0.19.0`, `ok: true`.
`bash scripts/check-surfaces.sh` -> `SURFACES_OK: browser, WSL CLI, Windows CLI and
Tauri desktop all carry UI sources 5e2820cb4e43f2b1`.
