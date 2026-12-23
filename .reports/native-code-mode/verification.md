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

## Critic remediation (2026-12-23)

The independent critic report (`.reports/native-code-mode/critic-review.md`) found no P0 on
the default MCP path, 8 P1s on the opt-in Code Mode path and 13 P2s. CM-FIX landed local
fixes; CM-CRITIC-FIX closed the remaining P1.7. Verified by unit tests:

- Heap cap `--max-old-space-size=256`, startup-only permission-flag retry, TypeScript
  strip-types flag only below Node 23.6.
- Wrapper prelude neutralizes `process.kill/exit/binding/dlopen` and `fetch`/`WebSocket`/
  `EventSource`, shadows `process` for user code (defense in depth; not a hard sandbox).
- Unix process-group kill and Windows `taskkill /T` on cancel/timeout.
- Fail-closed `permission_unavailable` when limited access needs approval and no UI SSE
  stream is attached (`stream::has_live_sse_client`).
- One final coordinator rescan per successful filesystem mutation; calls that rely on
  per-call `data.rescan` still converge once. `rescanned` flips only on `Ok`.
- Call log keeps the newest tail plus every failure; traces carry `callId`/`spillPath`.
- `fnscope mcp` stdio exposes only `code.run` and rejects legacy names when the server
  catalog is code-only; legacy mcp/cli/both surfaces remain unchanged.
- Residuals kept open in D-67: host-lane network is not isolated (Node permission model
  does not gate sockets; container lane is future work), MCP JSON-RPC carries no
  mode/access fields, and codegen stub parity remains outside this pack.

## Drift recorded

`docs/drift.md` D-67 (Open, owner native-code-mode) and its remediation note: the literal
`permission_unavailable` outcome and the stdio one-tool MCP gap are fixed (see above);
remaining open/accepted residuals are the policy-less MCP JSON-RPC route (defaults to the
scope mode and full access), the host-lane Node network limit, and the A/B codegen stub
fallback that required a manual TypeScript write.
