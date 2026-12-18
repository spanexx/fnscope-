# PRD-TRD — Clean shared composer and explicit context targets

Pack: `composer-context` (Phase 0 of the annotations/types stack)
Route: feature-pipeline

## Outcome

The Assistant drawer and the floating Live Operator use one clean composer. Long
prompts are accepted up to 50,000 characters with an explicit error above that
bound, auto-grow internally and expose a counter only near the limit. The docked
composer is vertically resizable with a persisted height. The floating Live Operator
remains an attached checkpoint: the round icon is the drag anchor and click target, the
expanded surface sits beside it (side with room, flips below near the top, clamped to
the viewport), only reply/progress scrolls, and the shared composer stays pinned at the
bottom and resizes vertically from its own top grip with persisted height. Both surfaces
share context state: automatic canvas
selection/view/project plus up to four explicit `@` mention chips that focus the
target. Slash commands switch mode or attach/clear context.

## Server (additive, no schema change)

- `AssistantRequest.contextRefs?: ContextRef[]`, `ContextRef { kind, id }`
  (camelCase JSON fields, default empty).
- `MAX_QUESTION_CHARS = 50_000`; `normalize_question` rejects with
  `question is too long ({n} characters; limit 50000)` (HTTP 400); no silent clip.
- `context_refs::resolve_context_refs(store, root, graph, scope_label, refs)`:
  - kinds `project`, `view` (`story|map|split|raw|node`), `schema`, `draft`,
    `function`, `file` (safe relative path only), `goal`, `skill`;
  - `type`/`model` return 400 until the Types / Models phase;
  - duplicate `(kind, id)` pairs are collapsed before enforcing `MAX_CONTEXT_REFS = 4`;
  - each target resolves against the project store/graph; unknown targets return 400;
  - combined block is clipped to `CONTEXT_REF_BUDGET = 12_000` characters with an
    explicit `[context truncated at 12000 chars...]` marker;
  - `answer_in_scope` appends the block after the shared goal/context context, so
    built-in, OpenCode and external engines all see the same targets.

## UI

- `ui/src/assistant/AssistantComposer.tsx` is the single composer used by
  `AssistantPanel` (variant `docked`) and `LiveOperatorHud` (variant `floating`).
  It renders the quiet context row (scope label, automatic Focus chip, explicit
  chips, `@` button), the auto-growing textarea, optional counter near 40,000
  characters, header/trailing slots, send/stop controls and the grouped `@`/`/`
  picker. No `maxLength` attribute is applied.
- `ui/src/lib/contextRefs.ts` owns pure helpers: target key/merge/remove (limit 4),
  `@` and `/` trigger detection, mention insertion, slash stripping, candidate
  filtering, labels, 50,000 limit and counter threshold.
- `AssistantProvider` derives the automatic target (`schema`/`draft`/`function`
  selection, else view, else project), loads project goals/skills for the picker,
  exposes `contextRefs` state and commands, and sends explicit refs with priority
  (clearing `fnId` for scope+refs when the target is not the focused function).
- Focus filtering (follow-up): `AssistantProvider` also builds `focusCandidates`
  (selected schema plus related schemas and touching drafts; selected draft plus
  wired peer schemas/drafts; selected function plus file, callers and callees;
  Node view schemas/drafts; Map view functions; plus the current view and
  project). Opening `@` with an empty query lists only those rows under
  `In this view` with a "Filtered to … · type to search all context" footer;
  any typed query searches the full project candidate list. A selection made via
  the picker immediately changes the focus filter.
- Skills (follow-up): slash mode lists each project skill as a command
  (`/teach`, `/builtin-default`), also matches `/skill`, `/skill teach` and
  name/id aliases, and selecting one attaches a `Skill · teach` context chip.
  The static active-only `/skill` command is removed. Custom skill folders and
  frontmatter names use the lowercased user-visible name
  (`.agents/skills/teach/SKILL.md`); names/slugs are unique per project,
  renaming moves the folder and legacy id-named folders are cleaned up.
- `App` passes `view`, `selection`, `schemas`, `drafts` and a `focusContextRef`
  callback into `AssistantProvider`; focusing selects schemas/drafts/functions,
  switches views, clears selection or opens the Goal workspace.
- `uiState` persists `assistantComposerHeight` and `liveOperatorComposerHeight`
  (0 = auto, 64..360). `hud.ts` owns the attached-panel placement helper
  `hudPanelLayout` (side with more room, preferred 420 / wide 560 width clamped to the
  available side with a 160 floor, flips below when under 220 px of room above, max
  height clamped to viewport margins) plus checkpoint clamp/default and drag helpers.
- `AssistantPanel` composer uses the shared component; the old 2,000-character
  limit and duplicate form are removed. `LiveOperatorHud` renders the expanded surface
  attached to the checkpoint: no detached card and no header drag handle; the upper
  reply/progress area scrolls inside `maxHeight` while the shared composer stays pinned
  at the bottom; the composer's top grip drags vertically and double-click resets to
  automatic height.

## Non-goals for Phase 0

- Types / Models schema 21, annotations schema 22, Change Blueprint schema 23 and
  `@annotation` are later phases; their refinements are locked in
  `docs/features/annotations-types/`.
- No new store tables or migrations.
