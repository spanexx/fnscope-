# VERIFY — Types/Models, Annotations and Change Blueprint

Pack: `annotations-types` (Phases 1-3)
Date: 2026-12-18
Worktree branch: `feature/goal-concepts`
Feature commits: `d1fb8fd` (Phase 1 Types/Models schema 21), `2aa4a1f` (Phase 2 Annotations schema 22 + Phase 3 Change Blueprint schema 23)

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (store 71 passed incl. types/annotations/change tests; server 331 passed incl. context_refs, changes locate_hunk, annotation tools, golden manifest + annotation-turn registry guard; all suites green) |
| `npm --prefix ui test` | pass (182 tests; new typeDefs, annotations, changeBlueprints helper tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (171 source files)` |
| `bash ui/build.sh` | rebuilt `ui/dist`; final stamp `cf1bf274b63d899b` |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK`: browser, WSL CLI, Windows CLI, Tauri desktop all at `cf1bf274b63d899b` |

## Phase 1 — Types / Models (schema 21)

1. **Model/store.** `TypeDefinition` (id, name, kind, description, fields, definition,
   sourceFile, origin, timestamps), `type_name_key` normalized cross-link, schema 21
   `type_definitions` table, forget cleanup, store CRUD with unique names/slugs and
   generated `type_<hex>` ids. `Step`/`steps` gained optional `line`, `endLine`,
   `codeHash` (JSON camelCase, persisted columns); TypeScript body adapter fills
   1-based start/end lines and `fnv1a:` step hash; other adapters use defaults.
2. **Store test.** `type_definitions_crud_validate_names_and_are_forgotten_with_the_project`
   passes (create/get/list/update/delete, duplicate name rejection, schema/type
   separation, forget removes rows).
3. **Context refs.** `context_refs` resolves `kind: "type"` and alias `"model"`;
   `resolves_schema_draft_goal_skill_function_and_file_targets` asserts type block
   (`Context target: model "Wallet"`, fields, definition, `Matching Blueprint schema:
   "Wallet"`) and schema block `Matching type/model: "Wallet"`; unknown type/model ids
   report `unknown context target: type:...`; traversal rejection remains.
4. **HTTP/CLI.** `/api/scopes/{id}/types` CRUD wired in `types.rs`; CLI `type list|show`
   tested parse; live CLI on Goal Walkthrough prints
   `type_000000000000000018f26ee455118e5a0000  model  Room`.
5. **UI browser evidence (new WSL server).** Goal workspace shows `Types / Models` tab;
   created type `Room` (model, fields id/roomNumber/status?, definition) through the
   form; folded row shows `MODEL links Schema Room model · 3 fields · ...`; expanding
   shows field table; `@` picker in Node view lists `Room Type / Model · model · links
   Schema Room`; selecting it inserts `@Room `, attaches chip `Type / Model · Room`, and
   opens the Goal workspace on the `Types / Models` tab. Creating a type dispatches
   `fnscope:context-library-changed` so the picker updates without reload (implemented;
   verified by UI build and code path).

## Phase 2 — Annotations (schema 22)

1. **Store.** `Annotation`, `AnnotationReply`, `AnnotationCounts`,
   `AnnotationDetail`; schema 22 tables `annotations`, `annotation_replies` with
   cascade/forget cleanup. `annotations_keep_status_authorship_and_are_forgotten_with_the_project`
   passes: user-created open annotation; invalid target kind rejected; agent `note`
   rejected, agent `planned` accepted; resolved_by rejects `agent`, accepts `user`;
   replies blocked once resolved; reopen clears resolved_by; dismissed history kept;
   forget clears both tables.
2. **Routes.** `/annotations` list/create/get/update/reply/resolve/dismiss/reopen wired
   in `annotations.rs`; list returns `{annotations, counts}` with `active = open+stale`.
3. **Context + exact counts.** `context_refs` supports kind `annotation`: `all` includes
   `open` and `stale` only, excludes `resolved`/`dismissed`, groups by target, caps at
   `ANNOTATION_CONTEXT_LIMIT = 25`, and always reports exact
   `showing X of Y open, Z stale`. `annotation_context_shows_exact_counts_and_excludes_resolved_and_dismissed`
   creates 32 annotations (25 open, 5 stale, 1 resolved, 1 dismissed) and asserts
   `showing 25 of 30 open, 5 stale`, excludes body text, and specific-id context includes
   replies (`agent [planned]: ...`). Every annotation block begins with the
   annotation-turn policy marker (read-only files, planned proposals only, never
   resolve).
4. **Agent tools + turn guard.** `annotation_tools_reply_only_with_planned_proposals_and_never_resolve`
   passes: `annotation.reply` always writes agent `planned` reply even when args try
   `status: resolved`/extra flags; annotation remains `open`; no `resolve` tool exists;
   `annotation.list active` returns count 1. `wave1_golden_tool_manifest_and_typed_specs`
   updated to include `annotation.get/list/reply`; plan mode advertises only
   `annotation.list/get`; annotation-turn registry (`build_registry(..., true, ...)`)
   hard-blocks `workspace.write_file`, `workspace.patch_file`, `workspace.generateCode`,
   `workspace.scanProject`, `workspace.invokeFn`, `blueprint.upsertSchema`,
   `blueprint.deleteSchema`, `terminal.run`, MCP and sub-agent delegation, while allowing
   `workspace.read_file`, `workspace.list_dir`, `annotation.list/get/reply`, `goal.get`.
   OpenCode native `bash` is guarded by the explicit policy block in the shared context
   (`Annotation context (annotation turn policy: read-only for files; reply with planned
   proposals only; never edit files, run shells, or resolve annotations directly).`) and
   documented as policy-level, not an OS hard block.
5. **UI browser evidence.** Goal workspace `Annotations` tab: created annotation on
   `type "Room"` (`Add status enum to Room model`), header counted `Open 1 · Stale 0 ·
   Resolved 0 · Dismissed 0`, folded row status `OPEN`; expanding showed body, target,
   replies empty state, buttons Send to assistant / Resolve / Dismiss. Clicking Send to
   assistant closed nothing, attached chip `Annotation · Add status enum to Room model`,
   filled the composer with `Review this annotation and reply with a planned proposal
   only...` and left Send enabled without auto-sending. Typing `@annotation` listed
   `annotation All open annotations · 1 open, 0 stale` and the individual annotation row;
   selecting the all-open row inserted `@annotation `, attached `Annotation · All open`,
   and opened the Annotations tab. CLI `annotation list` shows the annotation and
   `change list` shows linked blueprints.
6. **Resolved authority and history.** After verified apply the annotation moved to
   `resolved` with `resolvedBy: "apply"` and `changeId` set; it disappeared from Open &
   stale (header `1 resolved`) and is reachable under Resolved; never auto-deleted.

## Phase 3 — Change Blueprint (schema 23)

1. **Model/store.** `ChangePatch` with `deny_unknown_fields` rejects unknown fields like
   `content` (full-file rewrite payload) at deserialization; `ChangeBlueprint`,
   `ChangeCounts`; schema 23 tables `change_blueprints` and
   `change_blueprint_patches` (`proposed_json` holds targeted patch fields only) with
   cascade/forget cleanup. `change_blueprints_store_preview_patches_status_and_forget_cleanup`
   passes (preview create with annotation link and base hash, counts/list filter,
   applied stamps patches/appliedAt, promoted stamps promotedAt, link + resolved_by
   apply, rejected preview, forget clears both tables).
2. **Server guards.** `changes::tests::locate_hunk_rejects_full_file_rewrites_and_matches_targeted_lines`
   passes: full-file rewrite rejected, ambiguous hunk rejected, line-matched hunk
   accepted on the requested line and rejected on the wrong line, missing hunk rejected,
   unknown `content` field rejected.
3. **Browser/API end-to-end (WSL server health `ui_hash: 6d7055f64eea2bc5`).**
   - Annotation-driven preview created from UI form for `blueprint-demo.txt` hunk
     `status: string;` -> `status: 'open' | 'ready';`; server filled
     `baseHash: fnv1a:cc30de97115c`; row displayed `PREVIEW · 1 patch · compact`, linked
     annotation id, old/new snippets; notice said apply still required. File unchanged
     before apply.
   - Clicking `Apply targeted hunks` returned `APPLIED`, file became `status: 'open' |
     'ready';`, project rescanned, linked annotation became `resolved` with
     `resolvedBy: "apply"` and `changeId` matching the blueprint; Promote changed status
     to `PROMOTED` with notice.
   - API negative checks: full-file oldText -> HTTP 400 `full-file rewrites are not
     allowed; provide a targeted hunk`; patch containing `content` -> HTTP 400 `invalid
     change preview: unknown field content...`; second preview based on pre-apply content
     applied after file changed -> HTTP 400 `base hash mismatch in blueprint-demo.txt;
     file changed since preview`, blueprint status `stale`, file stayed at first
     replacement (no partial write).
   - CLI `change list` showed `[stale] Stale B`, `[applied] Stale A`, `[promoted] Add
     Room status union`; `change show` prints targeted patch lines. Demo file and
     annotation/blueprint test rows were removed after evidence; the Room type and teach
     skill remain as examples.

## Surface delivery

- Final UI source stamp: `cf1bf274b63d899b`; live WSL browser server on port 4310
  restarted from the final binary and `/api/health` reports `ok: true`,
  `version: 0.19.0`, `ui_hash: cf1bf274b63d899b`, `configured: true`,
  `opencodeAvailable: true`.
- WSL CLI reinstalled from the tree (`cargo install --path crates/fnscope-cli --locked
  --force --root ~/.local`); CLI `type`, `annotation`, `change` commands verified live.
- Desktop workflow run `50376127773` (commit `2aa4a1f`): `Package Windows CLI`,
  `Package Windows x64`, `Package macOS Intel` and `Package macOS Apple Silicon`
  succeeded; `Package Linux x64` failed in Tauri bundling when the bundler could not
  download its AppImage helper (`io: Connection refused`), a CI/network failure rather
  than a code gate; Windows/user surfaces built and installed.
- Windows CLI refreshed from `cli-windows-x64` artifact (`fnscope 0.19.0`, ui stamp
  `cf1bf274b63d899b`).
- Tauri desktop NSIS `fnscope_0.19.0_x64-setup.exe` from `desktop-windows-x64` installed
  silently (exit 0) and reopened; desktop loopback health on port 49677 reports
  `ui_hash: cf1bf274b63d899b`, `version: 0.19.0`, `ok: true`.
- `bash scripts/check-surfaces.sh` -> `SURFACES_OK: browser, WSL CLI, Windows CLI and
  Tauri desktop all carry UI sources cf1bf274b63d899b`.

## Follow-up after in-view annotation review (2026-12-18)

User feedback: annotations must be created directly on elements in every view
(Story, 1-Hop, Split, Raw, Node), not only via Goal workspace → Annotations; the
"No matching command." picker banner also floated above modals.

Changes:
- Shared `AnnotationsProvider` (fetch/cache all project annotations, active counts per
  target, refresh on `fnscope:context-library-changed`, anchored popover) and
  `AnnotateTargetButton` (data-annotate-target, active count badge, stops pointer/drag
  propagation). `AnnotationPopover` lists active annotations for the exact target with
  Resolve/Dismiss, creates a new open annotation from a short note, and links to the
  Annotations overview via `fnscope:open-annotations`.
- Inline buttons added in: NodeView function NodeCard, SchemaLayer schema card,
  DraftCard, new `ModelsStrip` model/type chips on the Node canvas; StoryView
  HeaderCard function actions, SchemaStory header, ScopeStory draft/schema rows,
  DraftStory (InspectSwitcher); MapView current function, caller cards, callee cards,
  SchemaMapPane current schema/neighbour rows, DraftMap, ScopeMapPicker rows; Split
  panes (InspectSwitcher); Raw header target + InspectSwitcher; SchemaInspector and
  DraftInspector headers; TypesPanel rows.
- Composer picker portal z-index lowered from 120 to 70 (below GoalDialog 75 and
  AppModal 90) and closes on outside pointerdown, so an empty-state "No matching
  command." banner cannot sit on top of an opened modal.

Browser evidence on rebuilt WSL server (health `ui_hash: 7777a31950067daa`, fresh
reload):
- Node view renders `[data-annotate-target]` buttons for the `Room` model chip, both
  schema cards (`Room`, `Reservation`) and both draft cards
  (`createReservation`, `checkAvailability`). Clicking `Annotate schema Room` opened
  the anchored popover (`ANNOTATE SCHEMA Room`), entering
  `Inline note from the Node schema card: add a status index.` and clicking
  `Add annotation` created the annotation, incremented the schema card badge to `1`,
  and the popover listed `ON THIS SCHEMA · 1 ACTIVE` with Resolve/Dismiss actions.
- Switching views with the selected `Room` schema showed annotate buttons in Story (2),
  1-Hop (2), Split (1), Raw (2), and Node (5 targets including model/draft/schema).
- Overlay check: typing `/zzz` in the composer showed `No matching command.` with
  picker z-index `70`; dispatching pointerdown and clicking Goal workspace closed the
  picker (`pickerPresent: false`) and opened the Goal dialog at z-75, so the banner no
  longer floats above the modal.
- UI tests 182 passed; `UI_CHECK_OK (173 source files)`; build stamp
  `7777a31950067daa`. Sample inline annotation kept on the Room schema for review.

Surface delivery for this follow-up: final workflow/install and `check-surfaces.sh` recorded in the ledger; final stamp `7777a31950067daa`.

## Follow-up after send/in-progress/workspace-menu review (2026-12-18)

User feedback:
1. In-view annotation rows had Resolve/Dismiss but no Send to assistant; sending did
   not open the assistant drawer automatically and stayed behind the modal when sent
   from the overview.
2. Annotations need visible IDs and a sent/in-progress state; the assistant needs the
   power to mark an annotation in progress, not just view Resolve/Dismiss.
3. Annotations/Types hidden inside Goal was confusing; the top bar should expose a
   Workspace dropdown (Goal, Annotations, Skills, Types / Models, Plan by patch).

Changes:
- `AnnotationsContext` popover rows now render the monospace annotation ID and have
  Send to assistant beside Resolve/Dismiss; clicking Send closes the popover,
  dispatches the chip + review prompt, and triggers `onOpenAssistant` in
  `AssistantProvider`; `App` passes `openAssistant`, and `openAssistantAt` closes Goal
  workspace before opening the drawer. Overview Send to assistant uses the same event.
- Annotation status `in_progress` (“In progress”) added to model/store/UI counts and
  filters (`active = open + stale + inProgress`); `POST /annotations/{id}/in-progress`
  and server auto-marking in `answer_in_scope` move only open/stale annotations on an
  actual sent turn; UI marks open/stale annotations when the turn is sent; agent tool
  `annotation.markInProgress` lets the assistant mark active annotations working (still
  no resolve/dismiss tool); `@annotation` exact count line keeps
  `showing X of Y open, Z stale` and appends `, W in progress` only when W > 0.
- TopBar replaces the single Goal button with a `Workspace` dropdown
  (`aria-label="Workspace menu"`, role menu) containing Goal, Annotations, Skills,
  Types / Models, Plan by patch; each opens the workspace directly on that section.

Browser verification on rebuilt WSL server (health `ui_hash: 60ba7d2b4a67bf58`):
- `Workspace menu` exists, old `Goal workspace` button absent; menu items were
  `Goal`, `Annotations`, `Skills`, `Types / Models`, `Plan by patch`; choosing
  Annotations opened the workspace directly on the Annotations tab (`Open 1 · In
  progress 0 ...`).
- Overview row showed its monospace annotation ID (`annotation_000...`) and buttons
  `Send to assistant`, `Resolve`, `Dismiss`; clicking Send closed Goal dialog
  (`dialogOpen: false`), opened the assistant drawer (`assistantOpen: true`), attached
  chip `Annotation · Inline note...` and filled the review prompt.
- Inline popover row on Room schema showed the annotation ID and `Send to assistant`,
  `Resolve`, `Dismiss`; clicking Send closed the popover and opened the assistant with
  chip + prompt.
- Sending a stub-captured assistant turn with that annotation context sent
  `contextRefs: [{kind:"annotation", id:"annotation_...0000"}]`; annotation status
  became `in_progress` (`counts.inProgress: 1`), and the popover rendered `IN PROGRESS`
  with its ID and Send/Resolve/Dismiss buttons. Sample annotation was reset to `open`
  after evidence.
- UI tests 182 passed; `UI_CHECK_OK (173 source files)`; build stamp
  `60ba7d2b4a67bf58`. Rust tests: store, context_refs 5, annotation tools 1 (including
  markInProgress), golden tool manifest (annotation.markInProgress) all passed.

Surface delivery for this follow-up: workflow run `50387448524` (commit `9f4bc8c`)
`Package Windows CLI`, `Package Windows x64` and `Package Linux x64` succeeded
(macOS jobs still in progress at recording time). Windows CLI from `cli-windows-x64`
installed at `%USERPROFILE%\.local\bin\fnscope.exe` (`fnscope 0.19.0`, ui stamp
`60ba7d2b4a67bf58`); Tauri NSIS `fnscope_0.19.0_x64-setup.exe` installed silently
(exit 0), app reopened and loopback health on port 49672 reports
`ui_hash: 60ba7d2b4a67bf58`, `version: 0.19.0`, `ok: true`. `check-surfaces.sh` with
explicit Windows paths reports all four surfaces `[PASS]` and `SURFACES_OK` at UI
sources `60ba7d2b4a67bf58`; WSL browser server on 4310 runs the same build.
