# VERIFY: Native Code Mode

**Slug:** native-code-mode
**Status:** Verified - final QuickJS verification (gates green, A/B v6 complete); surface installs post-merge
**Date:** 2026-12-23
**Branch / range:** `feature/native-code-mode`; QuickJS upgrade commit on top of the Node range `cf2aeb9..06c8a4e`
**PRD-TRD:** [PRD-TRD-native-code-mode.md](PRD-TRD-native-code-mode.md)
**IMPL:** [IMPL-native-code-mode.md](IMPL-native-code-mode.md)
**Detailed report:** `.reports/native-code-mode/verification.md`

## Gate evidence

The orchestrator ran every gate and owns the commit. These are the final-tree results.

| Gate | Command | Result | Evidence |
|---|---|---|---|
| Format | `cargo fmt --all -- --check` | PASS | `FMT_OK` |
| Workspace tests | `cargo test --workspace -- --test-threads=1` | PASS (17 test binaries, 998 tests, 0 failures; server `--lib` 436, CLI 107, agent 73, store 93) | `~/parity-logs/workspace-test-code-mode-qjs-final.log` |
| UI tests | `npm --prefix ui test` | PASS (195/195) | `npm test` |
| UI check | `npm --prefix ui run check` | PASS `UI_CHECK_OK (180 source files)` | `npm run check` |
| Culture | `bash scripts/check-culture.sh` | PASS `CULTURE_OK` (absolute-path literals fixed by constructing prefixes) | `CULTURE_OK` |
| Surfaces | `bash scripts/check-surfaces.sh` | browser PASS; installed WSL CLI, Windows CLI and Tauri desktop stale - post-merge rebuild | browser bundle matches source |
| A/B hotel run v6 | fixed prompt, model, thinking | DONE - QuickJS runtime, sealed final | numbers below |
| Post-impl sim | `bash docs/features/native-code-mode/simulate.sh` | SIM_OK, exit 0 | canonical sim; design sim archived at `archive/simulate-pre.sh` |

## QuickJS upgrade verification (2026-12-23)

- **Runtime:** embedded QuickJS-NG via pinned
  `rquickjs = { version = "0.15.0", default-features = false, features = ["std"] }` and a
  direct `rquickjs-sys = "0.15.0"`. Loader off, no module loader, no `futures`, C compiler
  (`cc`) required at build time. Node is no longer used by Code Mode; it remains for
  `workspace.invokeFn` in `runner/node.rs`.
- **Worker and caps:** each script runs on a dedicated `fnscope-code` thread with an 8 MB
  native stack. The QuickJS `Runtime` has a 256 MB hard memory limit (JS heap plus
  ArrayBuffer), a 1 MB JS stack and an interrupt handler wired to the 120 s clock (paused
  during approval waits) and `CancelToken`.
- **Sandbox:** only `__fnscope_call(name, argsJson)` and `__fnscope_log(text)` are host
  globals. Tests prove `process`, `fetch`, `WebSocket`, `EventSource`, `require` and
  `Buffer` are undefined and that `node:http`/`node:fs` imports are rejected.
- **Manifest, fixture counts:** `code_manifest.rs` generates the typed signature index from
  `ToolRegistry::specs()`. On the 62-tool test registry the index is **4,949 chars**; the
  full description is **5,659 chars (build)** and **5,664 chars (plan)** - **341** and
  **336** chars of headroom under the 6,000-char budget test.
- **Manifest, live catalog:** applying the current manifest text to the captured v6 catalog
  gives **5,426 chars (build)** / **5,431 (plan)**: a **4,716-char** signature index plus
  **708 chars** of preamble and rules. This is an exact reconstruction, not a new server
  render; the fixture and the live catalog differ slightly and both are recorded.
- **`fnscope-code` skill:** the canonical chaining recipe moved from `code.run` into a
  read-only built-in skill (`crates/fnscope-model/src/skills/fnscope-code.md`, **4,463
  chars**, surfaced only in code mode) that covers QuickJS limits, exact return shapes and
  gotchas, and one copy-ready one-script-per-phase workflow. The Code Mode guidance points
  to it once for multi-step work and says to skip it for simple single-call reads or Q&A.
- **Return hints:** `return_hint(name)` appends compact `->{...}` shapes and the
  `workspace.generateCode` hint adds `dryRun defaults true; false writes`;
  `workspace.read_file` now carries `->{path,text,truncated}`. Hints are manually curated
  beside the renderer because `ToolSpec` has no output schema;
  `return_hints_name_the_wrapped_payloads` covers them. The header legend is
  `str=string bool=boolean num=number obj=object`.
- **Nested shapes:** tests assert `blueprint.upsertSchema` shows relations, kind,
  targetSchemaId, sourceField, fields and fieldType; `blueprint.upsertDraft` shows steps,
  title, code, language, inputs and edges; `blueprint.wireEdge` shows the target fields.
- **One tool:** the server MCP endpoint returns only `code.run` in code mode from
  `code_run_spec`; the `fnscope mcp` stdio front-end exposes only `code.run` when the server
  catalog is code-only; legacy mcp/cli/both are unchanged.
- **Rescan:** `RescanCoordinator::rescan_code_batch` forces exactly one `GraphChanged`.
  Two writes publish one event, DB-only work publishes none, and the legacy `rescan` keeps
  its silent no-op (`two_file_writes_trigger_exactly_one_coordinator_rescan`).
- **Language:** `code.run`'s enum is `["javascript"]` (optional, default javascript); the
  server and CLI reject `typescript`.
- **CLI:** `fnscope code` remains a thin HTTP client posting `code.run`; no JavaScript runs
  in the CLI.

## Correction (2027-01-02): bounded REPL workers and snapshots

- Added `code_repl/pool.rs`: max 4 warm workers, 10-minute idle TTL, LRU eviction of the
  oldest idle worker (busy entries only when no idle slot exists), `shutdown_all`,
  `evict_session`, and `evict_project`; server shutdown, session reset/delete, watcher
  reset, and project removal call the matching lifecycle hook.
- `repl_snapshots` rows are capped at `MAX_REPL_SNAPSHOT_BYTES` (512 KiB); oversized
  writes are rejected/skipped (legacy oversized rows are not restored), and reset/delete/
  forget remove every engine snapshot for the assistant session.
- Tests added: pool bound/idle/LRU/shutdown/eviction unit tests; REPL oversized-snapshot
  warm test; store cap/reset/delete/forget tests; server session-reset, watcher-reset and
  project-removal lifecycle tests. Full gates run by the orchestrator.

## A/B v6 (QuickJS runtime, final)

- Fixed hotel prompt: 1,897 chars. Model: `opencode-go/subq-savant-1.4-free#max`. Thinking:
  max. `toolMode: code`.
- Root: `~/parity-runs/code-mode-v6`; scope `project-de0756a1b2c3d4e5`; session
  `as_000000000000000018f3c7fe7af981ac0000`; server log `~/parity-logs/code-mode-v6-server.log`.
- Outcome: sealed final, completion success. 4 schemas, 3 relationships, 5 core drafts;
  files `src/models.ts`, `src/hospitality.ts`, `src/hotelController.ts`. Live Node test
  through `workspace.invokeFn` passed: bookStay res-1 3 nights total 360 invoice inv-2;
  checkInGuest checked_in; checkOutGuest checked_out and room freed. Blueprint navigation
  was called.
- Steps 17; `code.run` 16; nested `code.call` 53; ActionProposed 16 / ActionStarted 16 /
  Observation 14 / ActionFailed 2. Three nested `code.call` failures inside scripts: two
  `workspace.read_file` on missing package.json/tsconfig.json and one `patch_file` fragment
  not found. 17 stream lines (16 tool_calls + 1 stop), 0 empty retries/fallbacks.
- Tokens: input 13,015; cached 116,992; output 9,279; reasoning 28,931; total 168,217.
- Wall: 448,094 ms (turn.finish; assistant message 448,108 ms).
- Rescans: 1 (`[rescan] scope=project-de0756a1b2c3d4e5 source=code files=2 fns=11 scan_ms=37`).
- vs Node Code Mode v3: steps 13 -> 17 (worse; target 3-6 missed); total 143,789 -> 168,217
  (+17.0%); input -5.3%; cached +31.3%; output -3.0%; reasoning -7.9%; nested calls -22.1%;
  wall -13.0% (515,346 -> 448,094 ms).
- vs MCP v5 (685,697 total / 310,599 ms / 10,190 reasoning / 18 steps): total -75.5%,
  steps -5.6%, reasoning +184%, wall +44.3%.

## Comparative table

| Metric | Node Code v3 (prior) | QuickJS v6 | MCP v5 | v6 vs v3 | v6 vs MCP |
|---|---:|---:|---:|---|---|
| Steps | 13 | 17 | 18 | +30.8% worse | -5.6% |
| `code.run` calls | 12 | 16 | - | +33.3% | - |
| Nested `code.call` | 68 | 53 | 47 | -22.1% | +12.8% |
| Input tokens | 13,737 | 13,015 | 54,581 | -5.3% | lower |
| Cached tokens | 89,088 | 116,992 | 610,304 | +31.3% | lower |
| Output tokens | 9,566 | 9,279 | 10,622 | -3.0% | lower |
| Reasoning tokens | 31,398 | 28,931 | 10,190 | -7.9% | +184% |
| Total tokens | 143,789 | 168,217 | 685,697 | +17.0% | -75.5% |
| Wall ms | 515,346 | 448,094 | 310,599 | -13.0% | +44.3% |
| Rescans | 1 | 1 | - | same | exactly one |
| Completion / accuracy | final, live test | final, live test | final | intact | intact |

The step deltas against MCP v5 are 17 vs 18 on this run; the old Node v3 table had 13 vs 18.

## Follow-up A/B (2026-12-23): `fnscope-code` arm and MCP/OpenCode rerun

Same fixed prompt, model and thinking, driven through the browser UI.

| Arm | Steps | Scripts/actions | Total | Reasoning | Wall ms |
|---|---:|---:|---:|---:|---:|
| MCP v5 (retained) | 18 | 47 actions | 685,697 | 10,190 | 310,599 |
| MCP v6 (rerun) | 19 | 28 actions | 573,660 | 7,692 | 183,002 |
| Code v6 (before skill) | 17 | 16 scripts | 168,217 | 28,931 | 448,094 |
| Code v8 (with `fnscope-code` + read_file hint) | 9 | 8 scripts | 136,586 | 48,291 | 546,702 |
| Code v9 (with the `wireEdge` rule) | 8 | 7 scripts | 82,654 | 21,367 | 302,159 |

All five sealed a final answer; Code v8/v9 and MCP v6 passed a live test. Code v8 vs v6:
steps -47.1%, total -18.8%, reasoning +66.9%, wall +22.0%. MCP v6 vs v5: total -16.3%, wall
-41.1%. Code v8 vs MCP v6: total -76.2%, wall +198.7%. After adding the `wireEdge` rule, Code
v9 hit 8 steps / 33 nested calls (0 failed) / 82,654 total / 302,159 ms: vs v8, total -39.5%,
reasoning -55.7%, wall -44.7%, nested failures 22 -> 0. Detailed caveats (D-69 scope-id
abort before the MCP rerun) are in `.reports/native-code-mode/verification.md`.

## Retained A/B evidence (prior Node runtime)

Kept as history. These numbers are not measurements of the QuickJS runtime.

### Code Mode v3 (retained, Node)

- Root: `~/parity-runs/code-mode-v3`; session `as_000000000000000018f3b5a7686295f50000`;
  server log `~/parity-logs/code-mode-v3-server.log`.
- 13 steps, 12 `code.run`, 68 nested `code.call`, 10 Observation, 2 ActionFailed, sealed final.
- Tokens: input 13,737; cached 89,088; output 9,566; reasoning 31,398; total 143,789.
- Wall: 515,346 ms. Rescan: 1 (`source=code`, `scan_ms=25`, 6 functions).
- Result: 4 schemas, 6 drafts (5 core + HotelController), 14 edges; live node test booked
  res-1 for 3 nights x 120 = 360, invoice paid, room available.

### MCP OpenCode arm v5 (retained baseline)

- Root: `~/parity-runs/final-mcp-opencode-v5`; session
  `as_000000000000000018f38a862a075f7b0000`; server log
  `~/parity-logs/final-mcp-opencode-v5-server.log`.
- 18 steps, 47 ActionProposed / 47 Started / 46 Observation / 1 ActionFailed, final.
- Tokens: input 54,581; cached 610,304; output 10,622; reasoning 10,190; total 685,697.
- Wall: 310,599 ms. The arm needed a codegen wrapper repair.

Older context: MCP 20 steps / 771,737 tokens / 329,037 ms; CLI 35 steps / 1,235,134 tokens.

## Verdict and honest trade-offs

- **Completion/accuracy held:** v6 sealed final, generated the three files, and the live
  booking/check-in/check-out test passed with one rescan.
- **Token win vs MCP holds:** 168,217 vs 685,697 (-75.5%), though v6 is 17.0% above the prior
  Node Code Mode v3 run (168,217 vs 143,789) and cached tokens rose 31.3%.
- **Step target still missed:** 17 steps (target 3-6); v6 is also 4 steps worse than Node v3.
  The one-script prompt did not collapse the run into a few scripts.
- **Reasoning and wall time:** reasoning fell 7.9% vs v3 but is still +184% vs MCP; wall fell
  13.0% vs v3 but is +44.3% vs MCP. Present it as a token optimization, not a speed win.
- **Codegen stub parity inflated v6 (honest finding):** `workspace.generateCode({dryRun:true})`
  planned only `models.txt` and `hospitality.txt`; the model then hand-wrote `src/models.ts`,
  `src/hospitality.ts` and `src/hotelController.ts` in a 7,088-char script, and later needed a
  `./models.ts` extension fix plus `import type` import repairs across several scripts (one
  `patch_file` failed). This is D-67 item (5) / D-68 codegen parity debt, outside this pack.
- **`workspace.read_file` return-shape gap (addressed):** two scripts in v6 guessed a
  string/`.content` return (actual `{text,...}`) and failed. A follow-up added the
  `->{path,text,truncated}` return hint and documented the shape in the `fnscope-code`
  skill; the recipe moved into that skill to keep the 6 KB budget comfortable.
- **Keep it opt-in:** `toolMode` still defaults to `mcp`. The v6 evidence supports an
  experimental mode, not a default change.

## Drift found during verification

`docs/drift.md` D-67 (Open, owner native-code-mode) with its notes, and D-68 (Open, owner
native-code-mode). D-67 item (5) stays open: v6 again needed manual TypeScript writes because
of the codegen stub fallback. D-68 records the MCP JSON-RPC policy gap, JavaScript-only, the
manifest counts (fixture 4,949 / 5,659 / 5,664; derived live 5,426 / 5,431 with a 4,716 index;
superseding the earlier 4,925/5,972/5,977 and 5,739 / 4,692 figures), the `cc` build
requirement, Node remaining only for `workspace.invokeFn`, and the completed v6 A/B. Its
read_file-hint note is now closed by the added hint; codegen stub parity stays open.
