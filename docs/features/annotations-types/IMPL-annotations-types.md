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
- [ ] Full gates, browser verification, surfaces install and docs update.

## Phase 2 — Annotations (schema 22)
- [ ] Model `Annotation`, `AnnotationReply`; store schema 22 tables/CRUD/counts; forget cleanup.
- [ ] HTTP routes list/create/get/update/reply/resolve/dismiss/reopen.
- [ ] Context ref `annotation` (`all` exact counts `showing X of Y open, Z stale`, specific with replies).
- [ ] Annotation turn policy guard: built-in write/shell hard block + OpenCode bash policy note.
- [ ] Agent tools `annotation.list`, `annotation.get`, `annotation.reply` (planned proposals only).
- [ ] UI `annotationDefs.ts` helpers, `@annotation` candidate, Annotations tab with filters,
      create form, replies, user Resolve/Dismiss/Reopen, Send to assistant (chip + prompt, no auto-send).
- [ ] CLI `annotation list|show`.
- [ ] Tests, browser verification, surfaces install and docs update.

## Phase 3 — Change Blueprint (schema 23)
- [ ] Model `ChangeBlueprint`, `ChangePatch`; targeted span/hunk replacement only, reject full
      file rewrites; base hash verification.
- [ ] Store schema 23 tables, CRUD, guarded apply helper, promotion/rejection, annotation resolution;
      forget cleanup.
- [ ] HTTP routes list/create/get/apply/promote/reject; apply validates base hashes, writes spans,
      rescans graph, resolves linked annotations with `resolved_by: "apply"`; stale/rejected writes
      nothing.
- [ ] Annotation-driven preview flow always generates preview (compact one-item allowed, no bypass).
- [ ] UI Change Blueprint preview/apply/promote in Annotations tab; compact one-item preview.
- [ ] CLI `change list|show` read-only; apply/promote browser/API only.
- [ ] Tests, browser verification, surfaces install and Phase 1-3 VERIFY/ledger/drift/contract docs.
