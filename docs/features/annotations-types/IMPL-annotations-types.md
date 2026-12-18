# IMPL — Types/Models, annotations and Change Blueprint

Pack: `annotations-types`
Route: feature-pipeline
Depends on: Phase 0 `composer-context` (shared composer, context refs, picker, focus filter).

## Phase 1 — Types / Models (schema 21)
- [x] Model `TypeDefinition`, `type_name_key`; optional `Step` spans `line`, `end_line`, `code_hash`.
- [x] Store schema 21 table `type_definitions`, CRUD + unique names/slugs, forget cleanup; `steps`
      span columns + load/insert mapping; TypeScript adapter populates spans/hash.
- [x] HTTP routes `/types` CRUD in `types.rs` wired through `lib.rs`.
- [x] Context refs `type` with `model` alias, schema/type cross-link; tests.
- [x] CLI `type list|show` read-only.
- [x] UI API/normalizers (`typeDefs.ts`), Goal workspace Types / Models tab + panel.
- [x] `@` picker Types / Models group and type mention focus opens Types tab.
- [x] Full gates, browser verification, surfaces install and docs update.

## Phase 2 — Annotations (schema 22)
- [x] Model `Annotation`, `AnnotationReply`; store schema 22 tables/CRUD/counts; forget cleanup.
- [x] HTTP routes list/create/get/update/reply/resolve/dismiss/reopen.
- [x] Context ref `annotation` (`all` exact counts `showing X of Y open, Z stale`, specific with replies).
- [x] Annotation turn policy guard: built-in write/shell hard block + OpenCode bash policy note.
- [x] Agent tools `annotation.list`, `annotation.get`, `annotation.reply` (planned proposals only).
- [x] UI `annotationDefs.ts` helpers, `@annotation` candidate, Annotations tab with filters,
      create form, replies, user Resolve/Dismiss/Reopen, Send to assistant (chip + prompt, no auto-send).
- [x] CLI `annotation list|show`.
- [x] Tests, browser verification, surfaces install and docs update.

## Phase 3 — Change Blueprint (schema 23)
- [x] Model `ChangeBlueprint`, `ChangePatch`; targeted span/hunk replacement only, reject full
      file rewrites; base hash verification.
- [x] Store schema 23 tables, CRUD, guarded apply helper, promotion/rejection, annotation resolution;
      forget cleanup.
- [x] HTTP routes list/create/get/apply/promote/reject; apply validates base hashes, writes spans,
      rescans graph, resolves linked annotations with `resolved_by: "apply"`; stale/rejected writes
      nothing.
- [x] Annotation-driven preview flow always generates preview (compact one-item allowed, no bypass).
- [x] UI Change Blueprint preview/apply/promote in Annotations tab; compact one-item preview.
- [x] CLI `change list|show` read-only; apply/promote browser/API only.
- [x] Tests, browser verification, surfaces install and Phase 1-3 VERIFY/ledger/drift/contract docs.

## Follow-up after user review (2026-12-18)
- [x] Fix picker overlay z-index (70 below Goal workspace 75 / AppModal 90) + outside pointerdown close so "No matching command." never sits above modals.
- [x] Add shared `AnnotationsProvider` + `AnnotateTargetButton` + anchored `AnnotationPopover` with quick create/Resolve/Dismiss and overview link.
- [x] Place inline annotate buttons on Node function/schema/draft cards + ModelsStrip type chips, Story HeaderCard/SchemaStory/ScopeStory/DraftStory, 1-Hop function/schema/draft panes + caller/callee cards, Split/Raw via InspectSwitcher + Raw target, Schema/Draft inspector headers and Types rows.
- [x] Update GRILL/contract/drift D-58; rebuild UI, reinstall surfaces, browser-verify in-view annotation and modal overlay fix.
- [x] Send to assistant button on every in-view popover annotation row; sending opens the assistant drawer automatically and closes Goal workspace first (D-59).
- [x] Visible annotation IDs in popover + overview; `in_progress` status/counts, send marking (UI + server auto-mark), `POST .../in-progress`, agent tool `annotation.markInProgress` (D-60).
- [x] Top-bar `Workspace` dropdown with Goal, Annotations, Skills, Types / Models, Plan by patch opening the workspace on that section (D-61).
