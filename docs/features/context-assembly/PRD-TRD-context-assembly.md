# PRD-TRD — Unified assistant context assembly (zero duplicates, zero silent loss)

Pack: `context-assembly` (follows `assistant-context` refactor and the 2026-12-28
context audit)
Route: feature-pipeline

## Outcome

Every assistant turn is assembled once by a typed assembler in
`crates/fnscope-server/src/assistant_context`. Context reaches the model exactly
once: quotes, explicit targets, selected source, scope index, breadcrumbs, screen
snapshot, boundary, goal pointer, focus note, replied-message excerpt and terminal
digest are deduplicated line-for-line. Nothing is silently clipped: the prompt
inlines the highest-priority sections up to 40,000 characters and writes the
complete deduped context to a capped temp spill file with a clear pointer; the
response summary and the UI "Context sent:" line report duplicates, omissions
inline and the spill. Stale `include` / `agentFocus` state is cleared when it goes
stale. All four engine paths (builtin agent, OpenCode, external engines, legacy
prompt) receive this one context.

## Server

### Typed sections and assembler (new files under `assistant_context/`)

- `sections.rs`: `Target` (function/file/scope/schema/draft/type/goal/skill/
  annotation/project/view/quote/screen/goal-pointer/focus/reply/terminal/
  breadcrumbs), `Claim { path, line, text }`, `Section { id, target, label, rank,
  body, claims, order }`, `RANK_*` constants, line-claim helpers
  (`claims_for_lines`), coverage test (`covered_by` — same path, line and
  `trim_end` text), quote/file-excerpt filters, snapshot canonicalization.
- `budget.rs`: `MAX_INLINE_CONTEXT_CHARS = 40_000`; inline selection (rank order,
  first non-fitting section cut at the remaining budget with a 200-char floor),
  spill outline + file rendering, `CONTEXT SPILL` header rendering, spill write
  through `fnscope_agent::spill::write_file`, and `AssistantContextSummary`
  reporting (`deduped`, `omittedInline`, `spilled`).
- `assemble.rs`: `PrepareInput` → `prepare()` (validation + section building,
  called before archiving; errors map to the existing 400 responses) and
  `Prepared::finish(FinishInput)` (adds replied-message excerpt and terminal
  digest, applies budget/spill; called after archiving). `assemble_context()` is
  the lib.rs entry point.
- Facade `assistant_context/mod.rs`: `AssistantContextSummary` gains
  `#[serde(default)] deduped: Vec<String>`, `#[serde(default)] omitted_inline:
  Vec<String>` (camelCase `omittedInline`) and `#[serde(skip_serializing_if =
  "Option::is_none")] spilled: Option<ContextSpill>` with `ContextSpill { path,
  chars, lines }`. `AssistantContextSummary` derives `Default`.
- `agent/model.rs`: `MAX_CONTEXT_CHARS` now aliases
  `assistant_context::MAX_INLINE_CONTEXT_CHARS` so the safety clip and the
  assembler budget are the same number.

### Builder changes (no text clippers, full provenance)

- `function.rs`: `build_context_parts` builds the full `AssistantContext` (full
  source, all steps, all callers/callees, all allowed related functions' full
  source). `render_prompt(ctx, head)` takes `SELECTED` or `TARGET`; `TARGET`
  renders `Context target: function ...` and omits the `Scope:` header (the
  assembler emits the scope header once). `function_claims(ctx)` returns the
  source lines of the function and its related functions. Step code excerpts
  whose text occurs in the source (whitespace-insensitive containment) are not
  repeated.
- `scope.rs`: full function index (no 60 cap); summary unchanged.
- `refs/*`: `resolve_blocks()` returns typed `RefBlock`s (kind, id, name, body,
  claims, goal/skill id, scope/view flags) with complete bodies (no clip_chars in
  goal/skill/schema/draft/annotation/type blocks and no 12,000-char ref budget);
  `resolve_context_refs()` remains as a thin wrapper joining the blocks for
  compatibility. Unknown targets still return the same 400 errors.
- `assistant.rs`: `AssistantRequest.quoted_ranges: Vec<QuotedFileRange>` (serde
  camelCase, default empty), `QuotedFileRange { id: String, path: String,
  start_line: usize, end_line: usize, text: String }` (aliases `startLine`/
  `endLine` via rename_all camelCase). Existing fields unchanged.
- `lib.rs`: removes the inline prompt composition (base context, breadcrumbs,
  boundary brief + snapshot JSON, goal pointer, refs, focus, activeContext,
  reply, terminal digest appends). Flow: validate question → `prepare` (maps Err
  to 400) → `mark_sent_in_progress` → archive → `finish` → build legacy prompt
  (`context` + `Question: <typed question>`) or pass `context` to the engine paths. The
  legacy `build_archived_layers` call gets the assembled context, the typed
  question, terminal digest `None` (digest is already a section) and the same
  active ids/file paths for memory hints.

### Dedupe rules (single pass, line identity = path + line + trimmed line text)

1. Quote lines covered by function source claims (selected, targets, included
   neighbours) or earlier quotes are dropped; fully covered quotes become a
   range-reference line; partial quotes keep only uncovered runs.
2. File targets: whole file excerpt; lines covered by function sources or quotes
   become range markers; function list drops already-included functions and is
   omitted entirely when a scope index is present.
3. Scope index emitted once (base or project target). Extra `project` targets
   dropped. `view` target dropped when a snapshot exists.
4. Snapshot canonicalization: top-level duplicate selection id arrays removed;
   `scope.kind`/`scope.path` removed when equal to `level`/`file`;
   `activeContext` collapsed (its `openDrawer` merged into the snapshot when
   missing; otherwise dropped) or kept alone when no snapshot exists.
5. Boundary block dropped when it is the function already present as a function
   section; for a file boundary whose file target is present the internal symbol
   list is skipped.
6. Goal pointer: omit `- Goal file:` when the active goal target is included; omit
   `- Active skill:` when the active skill target is included.
7. Function block: duplicate step code omitted; breadcrumb callers already listed
   in the function's Callers are skipped (empty breadcrumbs dropped); function
   targets equal to the selected function are not repeated.
8. Identical `(kind, id)` targets collapse (existing), max four targets kept.

### Budget / spill

- Order: quotes 10, focus 15, replied message 18, targets 20 (request order),
  selected source/scope 30, breadcrumbs 35, screen snapshot 40, terminal digest
  45, goal pointer 50. Typed question never counted or cut.
- Inline ≤ 40,000 chars including the spill header (header excluded when nothing
  spills). First non-fitting section is cut at the remaining budget (≥ 200 chars
  kept when available); later sections are omitted inline.
- Spill file: complete deduped context (all sections) with outline
  (`- line N: <label> (<chars> chars)`) and `## [i] <label>` section headers;
  written as `<spill root>/<scope>/context-<seq>.md`. Header lists the path,
  chars/lines, each not-fully-inline section with its start line, the read recipe
  (`workspace.read_file { path, offset, limit }`, `workspace.search_file`,
  `workspace.delete_temp_file`). Spill write failure keeps the explicit inline
  cut and reports the OS error in the header.
- Retention: `fnscope_agent::spill::ROOT_CAP_BYTES = 64 MiB`, oldest-first
  eviction after each write (never evicting files in the scope folder being
  written, and never the file just written) plus the existing project-forget,
  24-hour startup sweep and shutdown cleanup.

## UI

- `quotedRanges.ts`: add `toQuotedRanges()` returning `{id, path, startLine,
  endLine, text, comment?}` for the request; `quotedRangesPrompt` stays for compatibility
  but the provider no longer embeds quote text in `focus`. `FileEditorQuoteAction` includes
  an optional comment input (Enter or Quote to Assistant submits it); the comment is
  normalized to 500 chars, shown on the composer quote chip, and emitted as
  `User comment: ...` in that quote's prompt section.
- `AssistantProvider.tsx`: asks send `quotedRanges`; `focus` keeps mentions and
  (when the snapshot does not already name the same target) the agentFocus line
  with the honest wording "Current working focus (set by the assistant's
  app.focus) ..."; clear `include` on send, on selected function change and when
  an explicit target is added; clear `agentFocus` when the selection moves to a
  different function; restore include on failed send.
- `screenSnapshot.ts`: stop emitting `visibleBlockIds`; keep the rest of the
  snapshot shape.
- `context.ts` (`assistantContextLine`): append `· N deduped` and, when present,
  `· K spilled → <file basename>`; title adds deduped items, omitted inline
  sections and the full spill path + size. Uses the new summary fields, tolerant
  of older responses.
- The "Context sent:" line is shown where the summary is rendered today; no new
  surface.

## Contract / docs

- `docs/contract/rust-api.md` §60 (additive) documents `quotedRanges`,
  `AssistantContextSummary.deduped/omittedInline/spilled`, the assembler budget
  order, spill pointer and the supersession of §47's 12,000-char ref clip.
- `docs/drift.md` D-105 records the deliberate divergence from the
  composer-context GRILL clip/budget answers.
- `docs/STATUS.md` notes the unified assembler and spill.

## Non-goals

- No per-run deletion of spill files (capped directory chosen).
- No changes to the four-target request limit, question limit, target kinds or
  store schema.
- No new agent tool; reading uses the existing `workspace.read_file`/`search_file`
  spill access.
- No change to memory-hint selection or session token-ceiling math beyond the
  context now being one assembled string.

## Verification plan

- Unit tests in `assistant_context` for every dedupe rule, budget order/cut,
  spill outline/header, summary fields, source not clipped, step code omission,
  snapshot canonicalization, quote partial/full coverage, file excerpt filtering.
- `fnscope-agent` spill test for the 64 MiB-style cap eviction (small cap, oldest
  first, protected scope kept).
- Integration test through `answer_in_scope`/agent path asserting the assembled
  context contains the spill header and identical line once.
- UI unit tests for `toQuotedRanges`, summary line, include/agentFocus clearing.
- Gates: `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1`,
  UI build/check/test, `scripts/check-culture.sh`, `scripts/check-modularity.sh`,
  `scripts/check-surfaces.sh` (`SURFACES_OK`), browser lane or explicit PENDING.
