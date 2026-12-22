# Native Code Mode - verification evidence

Worker: CM-VERIFY (docs/verification). Date: 2026-12-23.
Branch: `feature/native-code-mode`. Implementation range: `cf2aeb9..06c8a4e`.
The orchestrator has run the gates below; CM-VERIFY did not run them itself.

## Gates

| Gate | Command | Status |
|---|---|---|
| Format | `cargo fmt --all -- --check` | PASS (`FMT_OK`) |
| Workspace tests | `cargo test --workspace -- --test-threads=1` | PASS (17 binaries, 0 failures; `~/parity-logs/workspace-test-code-mode.log`) |
| UI tests | `npm --prefix ui test` | PASS (195/195) |
| UI check | `UI_CHECK_OK` | PASS (180 source files) |
| Culture | `CULTURE_OK` | PASS |
| Surfaces | `bash scripts/check-surfaces.sh` | STALE installs after UI change: browser PASS; WSL CLI, Windows CLI and Tauri desktop need rebuild/install after merge |
| Sim | `bash docs/features/native-code-mode/simulate.sh` | PASS - SIM_OK, exit 0 |

## A/B setup

- Fixture/prompt: hotel hospitality (Room, Guest, Reservation; check-in/out; generate; live test).
- Model: `opencode-go/subq-savant-1.4-free#max`; thinking: max.
- Code Mode arm: built-in assistant, opt-in `toolMode: "code"` (same model/thinking; one-tool prompt).
- MCP arm: OpenCode sidecar, default `toolMode: "mcp"` with full MCP catalog.

## Code Mode v3 (retained)

- Root: `~/parity-runs/code-mode-v3`
- Session: `as_000000000000000018f3b5a7686295f50000`
- Server log: `~/parity-logs/code-mode-v3-server.log`
- Outcome: sealed final.
- Steps: 13.
- `code.run` calls: 12.
- Nested `code.call` traces: 68.
- Observations: 10. ActionFailed: 2.
- Stream lines: 13 (12 tool_calls + 1 stop). Empty retries: 0. Fallbacks: 0.
- Tokens: input 13,737; cached 89,088; output 9,566; reasoning 31,398; total 143,789.
- Wall: 515,346 ms.
- Rescans: 1 (`source=code`, `scan_ms=25`, 6 functions).
- Product result: 4 schemas, 6 drafts (5 core + HotelController), 14 edges; real
  `hospitality/hotel-controller.ts`; live node test booked res-1 for 3 nights x 120 = 360,
  check-in/check-out worked, invoice paid, room available, Blueprint view open.

## MCP OpenCode arm v5 (retained baseline)

- Root: `~/parity-runs/final-mcp-opencode-v5`
- Session: `as_000000000000000018f38a862a075f7b0000`
- Server log: `~/parity-logs/final-mcp-opencode-v5-server.log`
- Outcome: final.
- Steps: 18. ActionProposed/Started/Observation/ActionFailed: 47/47/46/1.
- Tokens: input 54,581; cached 610,304; output 10,622; reasoning 10,190; total 685,697.
- Wall: 310,599 ms.
- Note: the arm needed a codegen wrapper repair.

## Context arms

- Old MCP: 20 steps, 771,737 tokens, 329,037 ms.
- CLI: 35 steps, 1,235,134 tokens.

## Deltas (Code Mode v3 vs MCP v5)

| Metric | Code | MCP | Delta |
|---|---:|---:|---:|
| Steps | 13 | 18 | -27.8% |
| Total tokens | 143,789 | 685,697 | -79.0% (-541,908) |
| Input | 13,737 | 54,581 | -74.8% |
| Cached | 89,088 | 610,304 | -85.4% |
| Output | 9,566 | 10,622 | -9.9% |
| Reasoning | 31,398 | 10,190 | +208.1% |
| Nested calls | 68 | 47 | +44.7% |
| Wall ms | 515,346 | 310,599 | +65.9% |
| Rescans | 1 | - | exactly one |

## Reading

- Target 3-6 steps: **MISSED** (13). The model split the work into 12 scripts instead of one.
- Total-token target: **MET** (-79.0%), mostly from cached and input reduction.
- Completion/accuracy: **MET** (sealed final, real controller, live booking test, one rescan).
- Reasoning and wall time are the cost: +208.1% reasoning, +65.9% wall. Do not present this
  as a speed win.
- `toolMode` stays `mcp` by default; Code Mode is opt-in and reversible.
- Next tuning: manifest/namespace hints in the prompt, codegen parity (wrapper/stub repair),
  and the Scout3 step-count fixes before re-measuring.

## Drift recorded

`docs/drift.md` D-67 (Open, owner native-code-mode): no literal `permission_unavailable`
branch; the `fnscope mcp` stdio front-end still merges legacy tools with `code.run`; the MCP
JSON-RPC route has no mode/access fields so it defaults to the scope mode and full access;
Node's host-lane permission model does not restrict network; the A/B codegen stub fallback
required a manual TypeScript write.
