# IMPL — Clean shared composer and explicit context targets

Pack: `composer-context`
Route: feature-pipeline
Worktree: `feature/goal-concepts`

## Phase 0.1 — Docs and contracts
- [x] GRILL-composer-context.txt locked with decisions and WHY/SOURCE.
- [x] PRD-TRD-composer-context.md.
- [x] Annotations/types plan and four refinements recorded in
      `docs/features/annotations-types/GRILL-annotations-types.txt` and `PLAN.md`.
- [x] Additive contract §47 and drift D-53 recorded.

## Phase 0.2 — Server model and validation
- [x] `ContextRef` in `fnscope-model` (`kind`, `id`, camelCase).
- [x] `AssistantRequest.context_refs` (default empty) and `MAX_QUESTION_CHARS = 50_000`.
- [x] `normalize_question` rejects over-limit with explicit character count error.
- [x] `crates/fnscope-server/src/context_refs.rs`: resolver for project/view/schema/
      draft/function/file/goal/skill, dedupe then max 4, 12k budget with marker,
      safe relative file paths, reserved `type`/`model` error, unit tests.
- [x] `answer_in_scope` appends resolved refs after shared goal context.
- [x] `assistant.rs` tests for 50,000 limit and explicit rejection.

## Phase 0.3 — UI shared composer and context
- [x] `ui/src/lib/contextRefs.ts` pure helpers + tests.
- [x] `ContextRef`/`ContextCandidate` types and `AssistantRequest.contextRefs`.
- [x] `AssistantProvider`: automatic target, candidates, explicit chips, slash
      commands, focus callback, request assembly and reset on scope change.
- [x] `App`: pass view/selection/schemas/drafts and `focusContextRef`.
- [x] `AssistantComposer`: shared clean composer, grouped `@`/`/` picker,
      auto-grow, counter, docked resize grip with persistence.
- [x] `AssistantPanel`: switch to shared composer, remove `maxLength={2000}`.
- [x] `LiveOperatorHud`: switch to shared composer; expanded card drag + resize
      persisted, clamped to viewport; no `maxLength`.
- [x] `uiState`: `assistantComposerHeight`, `liveOperatorCardPos`,
      `liveOperatorSize` normalize/clamp/equality.
- [x] `hud.ts`: card size/position helpers + tests.

## Follow-up after user test (2026-12-18)
- [x] Focus-filtered `@` picker (`focusCandidates`) with empty-query restriction and full search on typing.
- [x] Skill slash commands per project skill (`/teach`, `/builtin-default`), `/skill` filtering aliases, visible `Skill · name` chip.
- [x] Name-based custom skill folder/frontmatter slug, unique names/slugs, rename moves folder, legacy id folder cleanup.
- [x] File context excerpt cap note (first 4,000 characters) and tests for name slugs/commands.
- [x] Re-verify browser + targeted/full tests; WSL install and server restart.
- [x] Restore the Live Operator to the attached checkpoint panel (remove detached card
      position/size state, header drag handle and corner resize); `hudPanelLayout` owns
      side choice, width/height clamping and top flip; composer pinned at the bottom
      with reply/progress scrolling above.
- [x] Shared floating composer grip drags vertically, persists
      `liveOperatorComposerHeight` (0 = auto, 64..360) and resets on double-click.
- [x] Update HUD layout/composer-height tests, docs, contract §47 and drift D-62.

## Phase 0.4 — Gates, surfaces and verification
- [x] `cargo fmt --all -- --check`, targeted and full workspace tests.
- [x] `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`.
- [x] `bash scripts/check-culture.sh`.
- [x] Browser verification of both composers, long text, resize/drag persistence,
      `@Wallet` focus in Node view, slash commands and API context refs.
- [x] Install browser server, WSL CLI, Windows CLI and Tauri desktop;
      `bash scripts/check-surfaces.sh` -> `SURFACES_OK`.
- [x] VERIFY-composer-context.md and goal ledger entry.
- [x] Commit and push to `feature/goal-concepts` (PR #62); stop before Phase 1.
