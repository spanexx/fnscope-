# Native Code Mode - verification evidence

Worker: CM-VERIFY (docs/verification), then CM-DOCS-QJS for the QuickJS upgrade and the
final A/B v6 evidence. Date: 2026-12-23.
Branch: `feature/native-code-mode`. Node range: `cf2aeb9..06c8a4e`; the QuickJS upgrade is
on top in this PR.
The orchestrator ran the gates below; the docs workers did not run them.

## Gates (final tree)

| Gate | Command | Status |
|---|---|---|
| Format | `cargo fmt --all -- --check` | PASS (`FMT_OK`) |
| Workspace tests | `cargo test --workspace -- --test-threads=1` | PASS (17 test binaries, 998 tests, 0 failures; server `--lib` 436, CLI 107, agent 73, store 93; `~/parity-logs/workspace-test-code-mode-qjs-final.log`) |
| UI tests | `npm --prefix ui test` | PASS (195/195) |
| UI check | `npm --prefix ui run check` | PASS `UI_CHECK_OK (180 source files)` |
| Culture | `bash scripts/check-culture.sh` | PASS `CULTURE_OK` (absolute-path literals fixed by constructing prefixes) |
| Surfaces | `bash scripts/check-surfaces.sh` | browser PASS; installed WSL CLI, Windows CLI and Tauri desktop stale - post-merge rebuild |
| A/B hotel run v6 | fixed prompt/model/thinking | DONE - QuickJS runtime, sealed final |
| Sim | `bash docs/features/native-code-mode/simulate.sh` | PASS - SIM_OK, exit 0 |

## QuickJS upgrade (2026-12-23)

- **Dependency:** `rquickjs = { version = "0.15.0", default-features = false, features = ["std"] }`
  plus a direct `rquickjs-sys = "0.15.0"`. Loader off, no module loader, no `futures`; `cc`
  required at build time. Node remains only for `workspace.invokeFn` (`runner/node.rs`).
- **Execution:** `code_mode.rs` runs each script on a dedicated `fnscope-code` worker thread
  (8 MB native stack). The QuickJS `Runtime` has a 256 MB hard memory limit (JS heap plus
  ArrayBuffer), a 1 MB JS stack and an interrupt handler wired to the 120 s clock (paused
  during approval waits) and `CancelToken`. Tests cover cancel, timeout and a memory bomb.
- **Sandbox:** only `__fnscope_call(name, argsJson)` and `__fnscope_log(text)` are host
  globals. `sandbox_exposes_no_host_globals` proves `process`, `fetch`, `WebSocket`,
  `EventSource`, `require` and `Buffer` are undefined; `node_module_imports_are_rejected`
  proves `node:http` and `node:fs` cannot load.
- **SDK:** `code_sdk.mjs` is a plain non-module prelude defining
  `globalThis.__fnscopeCreateSdk`. The proxy returns `data`; failures carry `FnscopeError`
  (`tool`, `kind`, `message`, `summary`, `hint`, `data`, `__fnscope`); `list()` returns
  `[{name, mutating, summary}]` (plan filters mutating), `index` is a lazy alias, and
  `log`/`console` go to the bounded capture.
- **Manifest fixture counts (62-tool test registry):** index **4,949 chars**; description
  **5,659 (build) / 5,664 (plan)**; headroom **341 / 336** under the 6,000-char budget test.
- **Manifest live catalog (derived):** applying the current manifest text to the captured v6
  catalog gives **5,426 chars (build)** / **5,431 (plan)** = **4,716-char index** + **708
  chars** of preamble/rules. Exact reconstruction from the captured description, not a new
  server render. Fixture and live differ slightly; both are recorded.
- **`fnscope-code` skill:** read-only built-in `SkillRecord` (`CODE_SKILL_ID`, 4,463 chars,
  `builtin: true`, code mode only) with QuickJS limits, exact return shapes/gotchas and one
  copy-ready one-script-per-phase recipe; `skill.get` returns `{skill, truncated}` and the
  skill is whole (`truncated: false`). The recipe moved here out of `code.run`.
- **Return hints:** `return_hint(name)` appends compact `->{...}` hints and
  `workspace.generateCode` adds `dryRun defaults true; false writes`. Hints are manually
  curated beside the renderer because `ToolSpec` has no output schema;
  `return_hints_name_the_wrapped_payloads` covers them. Legend:
  `str=string bool=boolean num=number obj=object`.
- **Nested shapes:** tests assert `blueprint.upsertSchema` shows relations, kind,
  targetSchemaId, sourceField, fields and fieldType; `blueprint.upsertDraft` shows steps,
  title, code, language, inputs and edges; `blueprint.wireEdge` shows target fields.
- **One tool:** the server MCP endpoint returns only `code.run` in code mode from
  `code_run_spec`; the `fnscope mcp` stdio front-end exposes only `code.run` when the server
  catalog is code-only; legacy mcp/cli/both are unchanged.
- **Rescan:** `RescanCoordinator::rescan_code_batch(scope, source)` shares the pipeline with
  `announce = true`; legacy `rescan` keeps the silent no-op. Code Mode calls it once after a
  successful filesystem-mutating call, so two writes publish exactly one `GraphChanged` and
  DB-only work publishes none (`two_file_writes_trigger_exactly_one_coordinator_rescan`).
- **Language:** `code.run`'s enum is `["javascript"]` (optional, default javascript); the
  server and CLI reject `typescript`.
- **CLI:** `fnscope code` is a thin HTTP client posting `code.run` to
  `POST /api/scopes/{scope}/agent/tools/call`; it embeds no JavaScript.

## A/B v6 (QuickJS runtime, final)

- Prompt: fixed hotel hospitality, 1,897 chars. Model:
  `opencode-go/subq-savant-1.4-free#max`; thinking max; `toolMode: code`.
- Root: `~/parity-runs/code-mode-v6`; scope `project-de0756a1b2c3d4e5`; session
  `as_000000000000000018f3c7fe7af981ac0000`; server log
  `~/parity-logs/code-mode-v6-server.log`.
- Outcome: sealed final, completion success. 4 schemas, 3 relationships, 5 core drafts;
  `src/models.ts`, `src/hospitality.ts`, `src/hotelController.ts`. Live Node test through
  `workspace.invokeFn` passed: bookStay res-1 3 nights total 360 invoice inv-2; checkInGuest
  checked_in; checkOutGuest checked_out and room freed. Blueprint navigation called.
- Steps 17; `code.run` 16; nested `code.call` 53; ActionProposed 16 / ActionStarted 16 /
  Observation 14 / ActionFailed 2. Three nested failures: two `workspace.read_file` on
  missing package.json/tsconfig.json, one `patch_file` fragment not found. 17 stream lines
  (16 tool_calls + 1 stop), 0 empty retries/fallbacks.
- Tokens: input 13,015; cached 116,992; output 9,279; reasoning 28,931; total 168,217.
- Wall: 448,094 ms (turn.finish; assistant message 448,108 ms).
- Rescans: 1 (`[rescan] scope=project-de0756a1b2c3d4e5 source=code files=2 fns=11 scan_ms=37`).
- vs Node Code Mode v3: steps 13 -> 17 (worse; target 3-6 missed); total 143,789 -> 168,217
  (+17.0%); input -5.3%; cached +31.3%; output -3.0%; reasoning -7.9%; nested calls -22.1%;
  wall -13.0% (515,346 -> 448,094 ms).
- vs MCP v5 (685,697 total / 310,599 ms / 10,190 reasoning / 18 steps): total -75.5%,
  steps -5.6%, reasoning +184%, wall +44.3%.

## Follow-up A/B (2026-12-23): `fnscope-code` skill arm and MCP/OpenCode rerun

Same fixed hotel prompt (1,897 chars), model `subq-savant-1.4-free`, thinking max, driven
through the fnscope UI in the browser, one project per arm.

| Arm | Steps | Scripts/actions | Nested calls | Input | Cached | Output | Reasoning | Total | Wall ms | Rescan |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| MCP v5 (retained 2026-12-22) | 18 | 47 actions | 47 | 54,581 | 610,304 | 10,622 | 10,190 | 685,697 | 310,599 | per tool |
| MCP v6 (OpenCode + MCP, rerun) | 19 | 28 actions | 28 | 63,299 | 494,080 | 8,589 | 7,692 | 573,660 | 183,002 | per tool |
| Code v6 (QuickJS, before skill) | 17 | 16 scripts | 53 | 13,015 | 116,992 | 9,279 | 28,931 | 168,217 | 448,094 | 1 |
| Code v8 (QuickJS + `fnscope-code` + read_file hint) | 9 | 8 scripts | 75 (22 failed) | 13,524 | 66,432 | 8,339 | 48,291 | 136,586 | 546,702 | 1 |
| Code v9 (QuickJS + `fnscope-code` + wireEdge rule) | 8 | 7 scripts | 33 (0 failed) | 11,181 | 45,184 | 4,922 | 21,367 | 82,654 | 302,159 | 1 |

- MCP v6 vs v5: total -16.3%, wall -41.1%, reasoning -24.5%, cached -19.0%, steps +1.
- Code v8 vs v6: steps -47.1%, total -18.8%, cached -43.2%, output -10.1%; reasoning +66.9%,
  wall +22.0%.
- Code v9 vs v8: steps -11.1%, total -39.5%, reasoning -55.7%, wall -44.7%; nested failures
  22 -> 0 (12 `wireEdge` calls, all ok).
- Code v9 vs v6: steps -52.9%, total -50.9%, reasoning -26.1%, wall -32.6%.
- Code v8 vs MCP v6: total -76.2%, steps -52.6%; reasoning +527.8%, wall +198.7%.
- Code v9 vs MCP v6: total -85.6%, steps -57.9%; reasoning +177.8%, wall +65.1%.
- Completion: all five sealed a final answer. Code v8/v9 and MCP v6 passed a live test
  (MCP: `npx tsx src/hotel.live.test.ts`; Code v9: `terminal.run` npm/tsx test). The 3-6 step
  target is still missed (8 is the closest), by every arm.
- Code v9 detail: `skill.get` once, 33 nested calls with 0 failures (12 `blueprint.wireEdge`,
  4 `upsertSchema`, 5 `upsertDraft`, 1 `generateCode` planning 6 files, 3 `write_file`, 2
  `read_file`, 4 `terminal.run`), files `src/hotel.ts` and `src/hotel.test.ts`, 1 rescan.
- Code v8 detail: the first script loaded the `fnscope-code` cookbook (`skill.get`); 3
  `workspace.read_file` calls succeeded; 22 nested `blueprint.wireEdge` failures
  (`targetId must not be empty`) were retried inside scripts and did not fail a top-level
  script; files `src/booking.ts`, `src/models.ts`, `src/hotelController.ts`.
- MCP v6 detail: tools were `skill.get`, `blueprint.*`, `generateCode` x2, `bash` x2,
  `read_file`, `write_file` x4, `app.navigate`, `todo_write` x3; the final reply notes codegen
  scaffold stubs (D-67) and money-field audit warnings.
- Caveats: the MCP arm's first attempt was aborted (D-69 scope-id bug) and the project was
  reset before the rerun; the code-mode arms ran on separate roots; no approval waits
  occurred (full access).

## Retained A/B evidence (prior Node runtime)

Kept as history; not measurements of the QuickJS runtime.

## Code Mode v3 (retained - PRIOR NODE RUNTIME)

- Root: `~/parity-runs/code-mode-v3`
- Session: `as_000000000000000018f3b5a7686295f50000`
- Server log: `~/parity-logs/code-mode-v3-server.log`
- Outcome: sealed final.
- Steps: 13. `code.run` calls: 12. Nested `code.call` traces: 68.
- Observations: 10. ActionFailed: 2. Stream lines: 13 (12 tool_calls + 1 stop).
- Tokens: input 13,737; cached 89,088; output 9,566; reasoning 31,398; total 143,789.
- Wall: 515,346 ms. Rescans: 1 (`source=code`, `scan_ms=25`, 6 functions).
- Product result: 4 schemas, 6 drafts (5 core + HotelController), 14 edges; real
  `hospitality/hotel-controller.ts`; live node test booked res-1 for 3 nights x 120 = 360,
  check-in/check-out worked, invoice paid, room available, Blueprint view open.

## MCP OpenCode arm v5 (retained baseline)

- Root: `~/parity-runs/final-mcp-opencode-v5`
- Session: `as_000000000000000018f38a862a075f7b0000`
- Server log: `~/parity-logs/final-mcp-opencode-v5-server.log`
- Outcome: final. Steps: 18. ActionProposed/Started/Observation/ActionFailed: 47/47/46/1.
- Tokens: input 54,581; cached 610,304; output 10,622; reasoning 10,190; total 685,697.
- Wall: 310,599 ms. Note: the arm needed a codegen wrapper repair.

## Context arms

- Old MCP: 20 steps, 771,737 tokens, 329,037 ms.
- CLI: 35 steps, 1,235,134 tokens.

## Deltas (QuickJS v6 vs prior arms)

| Metric | Node Code v3 | QuickJS v6 | MCP v5 | v6 vs v3 | v6 vs MCP |
|---|---:|---:|---:|---|---|
| Steps | 13 | 17 | 18 | +30.8% worse | -5.6% |
| `code.run` calls | 12 | 16 | - | +33.3% | - |
| Nested calls | 68 | 53 | 47 | -22.1% | +12.8% |
| Input | 13,737 | 13,015 | 54,581 | -5.3% | lower |
| Cached | 89,088 | 116,992 | 610,304 | +31.3% | lower |
| Output | 9,566 | 9,279 | 10,622 | -3.0% | lower |
| Reasoning | 31,398 | 28,931 | 10,190 | -7.9% | +184% |
| Total tokens | 143,789 | 168,217 | 685,697 | +17.0% | -75.5% |
| Wall ms | 515,346 | 448,094 | 310,599 | -13.0% | +44.3% |
| Rescans | 1 | 1 | - | same | exactly one |

## Reading

- Completion/accuracy: **MET** - sealed final, three real files, live booking/check-in/out
  test, one rescan.
- Step target 3-6: **MISSED** (17). The model still split the work into 16 `code.run` calls.
- Token target vs MCP: **MET** (-75.5%), but v6 is 17.0% above the prior Node Code Mode v3
  (168,217 vs 143,789) and cached tokens rose 31.3%.
- Reasoning/wall: reasoning -7.9% vs v3 but +184% vs MCP; wall -13.0% vs v3 but +44.3% vs MCP.
  Do not present this as a speed win.
- `toolMode` stays `mcp` by default; Code Mode is opt-in and reversible.

## Honest findings (not hidden)

- **Codegen stub parity inflated v6.** `workspace.generateCode({dryRun:true})` planned only
  `models.txt` and `hospitality.txt`; the model hand-wrote `src/models.ts`,
  `src/hospitality.ts` and `src/hotelController.ts` in a 7,088-char script, then needed a
  `./models.ts` extension fix and `import type` import repairs across several scripts (and
  one `patch_file` failed). This is D-67 item (5) / D-68 codegen parity debt, outside this
  pack.
- **`workspace.read_file` return-shape gap (addressed).** Two scripts guessed a
  string/`.content` return (actual `{text,...}`) and failed. A follow-up added the
  `->{path,text,truncated}` return hint and documented the shape in the `fnscope-code`
  skill; the recipe moved into the skill to keep the budget headroom.

## Drift recorded

`docs/drift.md` D-67 (Open, owner native-code-mode) plus notes, and D-68 (Open, owner
native-code-mode). D-67 item (5) stays open: v6 again needed manual TypeScript writes because
of the codegen stub fallback. D-68 records the MCP JSON-RPC policy gap, JavaScript-only, the
manifest counts (fixture 4,949/5,659/5,664; derived live 5,426/5,431 with a 4,716 index,
superseding 4,925/5,972/5,977 and 5,739/4,692), the `cc` build requirement, Node remaining
only for `workspace.invokeFn`, and the completed v6 A/B. A D-68 note closes the read_file-hint
item; codegen stub parity stays open.
