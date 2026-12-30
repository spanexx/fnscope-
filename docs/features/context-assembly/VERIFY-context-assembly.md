# VERIFY — unified assistant context assembly (zero duplicates, zero silent loss)

Pack: `context-assembly`
Branch: `feature/context-assembly` (PR #111, stacked on open PR #110 `refactor/assistant-context`)
Status: implemented and verified; human merge gates remain (PR #110 and #111).

## Acceptance evidence

| Check | Command | Result |
| --- | --- | --- |
| Pack + contract + drift | files under `docs/features/context-assembly/`, `docs/contract/rust-api.md` §60, `docs/drift.md` D-105 Resolved, `docs/STATUS.md` note | present |
| Format | `cargo fmt --all -- --check` | `FMT_OK` |
| Context unit tests | `cargo test -p fnscope-server --lib assistant_context -- --test-threads=1` | 31 passed, 0 failed |
| Route integration tests | `cargo test -p fnscope-server --lib part23 -- --test-threads=1` | 3 passed, 0 failed |
| Spill cap tests | `cargo test -p fnscope-agent --lib spill -- --test-threads=1` | 8 passed, 0 failed |
| Full workspace | `FNSCOPE_PYTHON=/usr/bin/python3 cargo test --workspace --target-dir <shared target> -- --test-threads=1` | 1151 passed, 0 failed (18 result groups; server lib 557 passed) |
| UI build | `bash ui/build.sh` | `dist/app.js` 2,472,925 bytes, `dist/app.css` 76,001 bytes, `dist/index.html` 1,283 bytes, stamp `f8b28d7c0e6e12ec` |
| UI source/bundle check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (252 source files)` |
| UI helper tests | `node --test ui/scripts/test-lib.mjs` | 244 passed, 0 failed |
| Modularity | `bash scripts/check-modularity.sh` | `MODULARITY_OK: scanned 678 files, 60 debt entries (hard cap 450 lines)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Surfaces | `bash scripts/check-surfaces.sh` | `SURFACES_OK` (browser, WSL CLI, Windows CLI, Tauri desktop all `f8b28d7c0e6e12ec`) |

### Surface rebuild evidence

Desktop workflow run `52398692364` on `feature/context-assembly` (`publish=false`) built
`cli-windows-x64` and `desktop-windows-x64`. Installed the Windows CLI with
`scripts/install-windows-cli.sh` (stamp `f8b28d7c0e6e12ec`) and the Tauri NSIS installer with
`/S` (stamp `f8b28d7c0e6e12ec`); rebuilt/installed the WSL CLI with `cargo install --path
crates/fnscope-cli --locked --force --root ~/.local`. `check-surfaces.sh` then printed
`SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources f8b28d7c0e6e12ec`.

### Environment note for the full workspace run

The shared WSL target directory is also used by other active worktrees on this host, so the outer
command uses `--target-dir` (equivalent to the usual target directory) and pins the documented
`FNSCOPE_PYTHON` override so a nested `cargo check`/Python probe does not block on the shared
build lock or a 3-second startup under host load. Running the same tests individually passed
(4.42 s for `a_rust_type_error_returns_real_file_line_diagnostics`, 0.08 s for
`tail_question_keeps_hidden_blocks_out_of_the_typed_question`).

## Test map

- `assistant_context::assemble_tests`: covered quote suppressed + deduped; partial quote and
  unsaved edit (never suppressed); overlapping/duplicate quotes; snapshot field
  canonicalisation + activeContext collapse (including the real `Active context: {...}` UI
  prefix) and unstructured/no-snapshot fallback; function boundary drop; priority inline order
  (quote < focus < reply < selected); spill file outline/header/read recipe/summary
  (`deduped`, `omittedInline`, `spilled`, `sourceTruncated`), fitting context writes no spill,
  lower-priority terminal spill keeps selected source complete inline, unknown target rejected,
  malformed quotes (empty path, overflowing line numbers, missing required text) rejected.
- `assistant_context::budget::tests`: first non-fitting section gets a >=200-char head + cut
  marker; later sections are omitted; a remainder under the floor omits the section whole.
- `assistant_context::refs::file::tests`: file excerpt line coverage markers, only-unincluded
  function list, scope-index omission and all-included marker.
- `assistant_context::store_tests`: project/view target dedupe in scope and function turns;
  identical `(kind, id)` targets collapse and report a deduped note; file target skips
  already-shown lines and included functions; file boundary skips internal symbols when a
  file target exists; goal pointer omits `- Goal file:` and `- Active skill:` only when those
  targets are included (and keeps the complete pointer otherwise).
- `assistant_context::tests`: complete source (no trim) and step code already present in source
  is not repeated.
- `assistant_context::refs::tests`: complete annotation listing (the old 25-list clipper is
  removed; all active annotations listed) and complete explicit file targets.
- 2026-12-30 quote comments: `npm --prefix ui test` → 260 pass, 0 fail; `npm --prefix ui run
  check` → `UI_CHECK_OK (306 source files)`; `bash ui/build.sh`; `bash scripts/check-modularity.sh`
  → `MODULARITY_OK` (786 files, 59 debt entries). Rust `quote_comment_tests` covers
  `User comment: ...` in the assembled prompt; `cargo fmt --all -- --check` pass.
- `tests::part23`: stateless route assembles a covered quoted range once (identical source line
  appears once; `deduped` reported), a 45,000-char source spills with `CONTEXT SPILL` header,
  readable file path, complete spill content and bounded inline prompt, and overflowing quote
  line numbers return HTTP 400 without reaching the model.
- `fnscope_agent::spill`: cap evicts oldest files outside the protected scope, keeps the active
  scope readable, and still passes the existing stale cleanup and registry tests.
- UI (`ui/scripts/test-lib.mjs`): `toQuotedRanges`, summary line/title with deduped/omitted/
  spill (and older-response tolerance), scope-only disclosure predicate (`hasContextDisclosure`
  covers callers/steps/deduped/omitted/spilled and the panel uses it), honest working-focus
  note/skip when snapshot names the target, focus stale on selection change, active-context
  header without `visibleBlockIds`, and provider source assertions for typed `quotedRanges`,
  no quote text in `focus`, include clearing/restoration and selection-change hygiene.

## Browser lane

Setup: built `ui/dist` + `fnscope` from the final worktree; fresh temp DB with a temp copy of
`sample_app`; mock LLM at `http://127.0.0.1:4399/v1` with `agentRuntime=builtin`; server at
`http://127.0.0.1:4315` (`ui_hash f8b28d7c0e6e12ec`). In-app browser tab on `/`.

Hard known checks and observed evidence (final round):

1. Load: workspace renders, `GET /api/health` returns `ok:true`, configured builtin runtime;
   console error list `[]`.
2. Scope-only disclosure (post-critic fix): cleared automatic context, asked "What is this
   project?"; badge rendered (`0 callers · 0 steps`) with title
   `Context sent: selected source · 0 callers · 0 callees · 0 steps · 6 deduped`
   and `Deduped: project target (scope context already shown); snapshot ...; active context
   (collapsed into the screen snapshot; duplicate view/selection/scope fields dropped)`.
3. Quote UI: dispatching `fnscope:quote-range` showed the quote chip `Quotesrc/big.ts:1`; it
   was cleared after send (`chips: 0`).
4. Typed request (captured with a page fetch wrapper): `quotedRanges` present with
   `{id, path, startLine, endLine, text}` (length 1, expected quote text), `focus: null` (no
   quote text embedded in focus), `activeContext` parsed keys
   `activeScope, activeView, selected, openDrawer` with no `visibleBlockIds`.
5. Request/response: `POST /api/scopes/default/assistant` returned HTTP 200; response
   `context` contained `deduped` (6 entries), `omittedInline` (4 entries: quoted range,
   selected function, screen snapshot, goal pointer), `spilled {path: /tmp/fnscope-spill/s4/context-4.md, chars: 47861, lines: 63}`,
   `sourceTruncated: true`.
6. DOM disclosure: badge title read
   `Context sent: selected source (trimmed) · 0 callers · 0 callees · 2 steps · 6 deduped · 4 spilled → context-4.md`
   with `Deduped: ...`, `Omitted inline: ...` and
   `Spill file: /tmp/fnscope-spill/s4/context-4.md (47861 chars, 63 lines)`.
7. Spill file on disk: `wc -c -m -l` = 63 lines, 47,861 chars, 47,865 bytes; header
   `Context spill — complete assembled context for scope "Default"`; outline starts
   `- line 8: quoted ... (45061 chars)`, `- line 12: selected function ... (1104 chars)`.
8. Network + console: the assistant POST completed 200; console errors on the fresh tab were
   `[]`.

Bug found and fixed by round 1: the composer sends `Active context: {...}` with a prefix, so
the first server collapse parser left it as an unstructured section. `parse_active_context`
now accepts the optional prefix; final rounds show
`active context (collapsed into the screen snapshot; duplicate view/selection/scope fields dropped)`
in `deduped` and no unstructured section.

## Critic verdicts (read-only live-probe subagents)

- Behavior & Experience: PASS. Probed covered/partial/duplicate quotes, snapshot collapse,
  scope turn, no-snapshot/unstructured activeContext, file refs and spill files. P2s:
  scope-only turns used to hide the disclosure badge (fixed with `hasContextDisclosure`);
  scanner source lines that drop `export ` or indentation do not match quoted declaration
  lines (strict locked text identity; parser out of scope); function focus survives selecting
  no function (literal GRILL wording "different function"); spill-write-failure compact line
  has no count (PRD only appends spilled when a spill exists; title still lists omitted).
- Metrics & Efficiency: PASS. Probed a 44,999-char/1,000-line quote with duplicates + snapshot:
  spill 49,200 chars / 1,094 lines matched reported `spilled` and file size; 8 outline entries
  matched 8 headings; deduped/omitted counts and priority order matched; max context source
  file 345 lines, all under 450, none in debt manifest. P2s: duplicate identical `contextRefs`
  were silent in `deduped` (fixed); archived spill filename `context-s<seq>.md` vs contract
  `context-<seq>.md` (fixed to `context-<seq>.md`).
- Reliability & Edge Cases: FAIL then fixed. Found P1: `startLine = usize::MAX` with multi-line
  quote text overflowed `start_line + offset` and panicked (HTTP 500); now validated with
  `checked_add`, saturating arithmetic and 400 response (route + unit regression tests). P2s
  fixed: missing quote `text` is rejected (required by contract), empty quote path is rejected
  instead of silently dropping text, spill cap enforcement is serialized with a mutex.
  Accepted P2: project-forget only removes registered agent scope folders, while context
  spills live under `s<assistant_seq>` folders (bounded by 64 MiB root cap, startup 24 h sweep
  and shutdown removal); concurrent cap semantics now serialized locally per process.

## Accepted P2 limits

- Quote dedupe is deliberately exact line text after trailing-whitespace trim; scanner
  `source_code` first lines that omit `export`/indent are not suppressed (no silent loss;
  fixing belongs in the scanner/parser, outside this pack's scope).
- `agentFocus` clears only when another function is selected, per the locked GRILL wording.
- Project-forget cleanup does not enumerate `s<assistant_seq>` context spill folders; the
  existing 64 MiB root cap, 24-hour startup sweep and shutdown removal bound them.

## Retention choice

Capped shared spill root (not per-run deletion): `fnscope_agent::spill::ROOT_CAP_BYTES = 64 MiB`,
oldest-first eviction outside the protected active scope folder after each write, plus the
existing project-forget removal, 24-hour startup sweep and shutdown removal of folders created
this process. This keeps the active turn's spill readable while bounding disk growth.

## Limits / remaining user gates

- Merge PR #110 (`refactor/assistant-context`) and this stacked PR: PR merge is the human gate.
- Surface rebuild/install is tracked in the gate row above and the delivery report.
