# IMPL — Unified assistant context assembly

Pack: `context-assembly`
Branch: `feature/context-assembly` (stacked on `refactor/assistant-context`, PR #110)
Inputs: `GRILL-context-assembly.txt`, `PRD-TRD-context-assembly.md`

## Worktree / baseline

- [x] Clean worktree on `feature/context-assembly`; baseline
  `cargo test -p fnscope-server --lib context` green before edits.

## Server

- [x] `crates/fnscope-agent/src/spill.rs`: `ROOT_CAP_BYTES = 64 MiB`,
  `enforce_cap_at(root, max_bytes, protect_dir)`, oldest-first file eviction,
  called from `write_file`; unit test with explicit mtimes, small cap and a
  protected scope folder.
- [x] `assistant_context/sections.rs`: `Target`, `Claim`, `Section`, ranks,
  line-claim builder, `covered_by` text-equality coverage, quote filter, file
  excerpt filter, snapshot canonicalizer, labels.
- [x] `assistant_context/budget.rs`: inline selection, spill outline + file +
  header rendering, `spill::write_file` call, fallback header on write error,
  summary fill.
- [x] `assistant_context/assemble.rs`: `PrepareInput`, `Prepared::finish`,
  `FinishInput`, section building in dedupe order (base, function targets, quotes,
  file targets, other targets, snapshot + activeContext + boundary, focus, goal
  pointer with skips, breadcrumbs, reply, terminal digest). Split into
  `quotes.rs`, `screen.rs`, `breadcrumbs.rs`, `goal_pointer.rs`,
  `ref_sections.rs` to stay under the 450-line hard cap.
- [x] `function.rs`: full record (no clips), `SELECTED`/`TARGET` render, claims,
  step-code dedupe, source never trimmed; keep `build_context` compatible wrapper
  (full source).
- [x] `scope.rs`: full index.
- [x] `refs/*`: structured `RefBlock`s, full bodies, goal/skill id metadata;
  `resolve_context_refs` wrapper; tests updated to complete-content expectations.
- [x] `AssistantRequest.quoted_ranges` typed additive field; summary fields +
  `Default`; re-exports in `assistant.rs`.
- [x] `lib.rs`: replace inline composition with `prepare` → validation/annotations
  → archive → `finish`; single assembled context for builtin, OpenCode, external
  and legacy prompts; no terminal digest appended per engine; legacy layers get
  context + typed question.
- [x] `agent/model.rs` `MAX_CONTEXT_CHARS` aliases the assembler constant.
- [x] Tests: dedupe classes, budget order/cut, spill header/outline/path readable
  through `workspace.read_file` rule, summary fields, `source_truncated` when the
  source is spilled, full source not clipped, step code omission.

## UI

- [x] `quotedRanges.ts`: `toQuotedRanges()`.
- [x] `AssistantProvider.tsx`: send `quotedRanges`; focus without quote text;
  agentFocus line only when the snapshot does not carry the same target with the
  honest wording; clear include on send/selection/explicit target; clear
  agentFocus on different-function selection; restore include on failed send.
- [x] `screenSnapshot.ts`: remove `visibleBlockIds` (the misleading field lived
  in `contextHeader.ts`; removed there and from `App.tsx`).
- [x] `context.ts` summary line/title for deduped + spilled.
- [x] UI tests (test-lib) for the above; `ui/build.sh`, `check-ui.mjs`,
  `test-lib.mjs`.

## Docs / contract

- [x] `docs/contract/rust-api.md` §60 additive; §47 supersession note.
- [x] `docs/drift.md` D-105 (Open at start, Resolved at verify).
- [x] `docs/STATUS.md` note.
- [x] `.reports/goal-context-assembly.md` ledger with decisions/iterations.
- [x] `VERIFY-context-assembly.md` with real command receipts.

## Gates

- [x] `cargo fmt --all -- --check`
- [x] `cargo test --workspace -- --test-threads=1`
- [x] `bash ui/build.sh` (committed `ui/dist`)
- [x] `node ui/scripts/check-ui.mjs`, `node --test ui/scripts/test-lib.mjs`
- [x] `bash scripts/check-culture.sh`
- [x] `bash scripts/check-modularity.sh`
- [x] `bash scripts/check-surfaces.sh` → `SURFACES_OK`
- [x] Browser lane if a local browser is reachable; otherwise mark `PENDING`
  with the exact reason.

## Delivery

- [x] Single commit(s) on `feature/context-assembly`; PR from the branch; never
  commit red.
- [x] Report: PR link https://github.com/spanexx/fnscope-/pull/111, verified gates, no
  pending surfaces, capped spill-root retention choice.

## Delivery note - quote comments (2026-12-30)

- `QuotedFileRange` gains optional `comment` (`normalizeQuotedRange` trims/caps at 500,
  `toQuotedRanges`/`quotedRangesPrompt` include it, `FileEditorQuoteAction` has a
  `data-quote-comment` input, `FileEditor` submits `{ ...quoteRange, comment }`, chips show
  `data-quoted-range-comment`). Server `QuotedFileRange.comment` (`#[serde(default,
  skip_serializing_if)]`) emits `User comment: ...` in `quotes.rs`; new
  `assistant_context::quote_comment_tests` proves it reaches assembled context.
- Contract §60, drift D-119, PRD-TRD and VERIFY updated; UI tests extended for comment
  normalization, request payload and prompt text.
