# VERIFY: Native Code Mode

**Slug:** native-code-mode
**Status:** Verified (product gates green; surface installs still to rebuild after merge)
**Date:** 2026-12-23
**Branch / range:** `feature/native-code-mode`, implementation `cf2aeb9..06c8a4e`
**PRD-TRD:** [PRD-TRD-native-code-mode.md](PRD-TRD-native-code-mode.md)
**IMPL:** [IMPL-native-code-mode.md](IMPL-native-code-mode.md)
**Detailed report:** `.reports/native-code-mode/verification.md`

## Gate evidence

The orchestrator ran every gate and owns the commit. The initial gates ran on
`cf2aeb9..06c8a4e`; the critic remediation touched `code_mode.rs`, `stream.rs`, `lib.rs`
and `mcp.rs`, and `cargo fmt --all -- --check` plus the full workspace suite were re-run on
the final tree. The surface installs remain a post-merge step.

| Gate | Command | Result | Evidence |
|---|---|---|---|
| Format | `cargo fmt --all -- --check` | PASS | `FMT_OK` |
| Workspace tests | `cargo test --workspace -- --test-threads=1` | PASS (17 binaries, 0 failures) | `~/parity-logs/workspace-test-code-mode.log` |
| UI tests | `npm --prefix ui test` | PASS (195/195) | `npm test` |
| UI check | `UI_CHECK_OK` | PASS (180 source files) | `npm run check` |
| Culture | `CULTURE_OK` | PASS | `bash scripts/check-culture.sh` |
| Surfaces | `bash scripts/check-surfaces.sh` | PENDING rebuild after merge: installed WSL CLI, Windows CLI and Tauri desktop carry the prior UI hash | browser bundle matches source; rebuild/install all three surfaces |
| A/B hotel run | fixed prompt/model/thinking | DONE (retained evidence); step target missed, token target met | numbers below |
| Post-impl sim | `bash docs/features/native-code-mode/simulate.sh` | SIM_OK, exit 0 | canonical sim; design sim archived at `archive/simulate-pre.sh` |

## Retained A/B evidence

Fixed prompt: hotel hospitality. Model: `opencode-go/subq-savant-1.4-free#max`. Thinking: max.

### Code Mode v3 (retained)

- Root: `~/parity-runs/code-mode-v3`
- Session: `as_000000000000000018f3b5a7686295f50000`
- Server log: `~/parity-logs/code-mode-v3-server.log`
- 13 steps, 12 `code.run` calls, 68 nested `code.call` traces, 10 Observation,
  2 ActionFailed, sealed final.
- Tokens: input 13,737, cached 89,088, output 9,566, reasoning 31,398, total 143,789.
- Wall: 515,346 ms.
- Rescan: 1 (`source=code`, `scan_ms=25`, 6 functions).
- Stream: 13 lines (12 tool_calls + 1 stop), 0 empty retries, 0 fallbacks.
- Result: 4 schemas, 6 drafts (5 core + HotelController), 14 edges, real
  `hospitality/hotel-controller.ts`; live node test booked res-1 for 3 nights x 120 = 360,
  check-in/check-out worked, invoice paid, room available, Blueprint view open.

### MCP OpenCode arm v5 (retained baseline)

- Root: `~/parity-runs/final-mcp-opencode-v5`
- Session: `as_000000000000000018f38a862a075f7b0000`
- Server log: `~/parity-logs/final-mcp-opencode-v5-server.log`
- 18 steps, 47 ActionProposed / 47 Started / 46 Observation / 1 ActionFailed, total final.
- Tokens: input 54,581, cached 610,304, output 10,622, reasoning 10,190, total 685,697.
- Wall: 310,599 ms. Final. The arm needed a codegen wrapper repair.

Older context: MCP 20 steps / 771,737 tokens / 329,037 ms; CLI 35 steps / 1,235,134 tokens.

## Comparative table

| Metric | Code Mode v3 | MCP v5 | Delta | Target | Verdict |
|---|---:|---:|---:|---|---|
| Steps | 13 | 18 | -27.8% | 3-6 steps | **MISSED** (13) |
| Total tokens | 143,789 | 685,697 | -79.0% | << 685,697 | **MET** |
| Input tokens | 13,737 | 54,581 | -74.8% | lower | met |
| Cached tokens | 89,088 | 610,304 | -85.4% | lower | met |
| Output tokens | 9,566 | 10,622 | -9.9% | lower | marginal |
| Reasoning tokens | 31,398 | 10,190 | +208.1% | lower | **trade-off** |
| Nested tool calls | 68 | 47 | +44.7% | - | more work per step |
| Wall time | 515,346 ms | 310,599 ms | +65.9% | faster | **slower** |
| Rescans | 1 | - | - | exactly 1 | MET |
| Completion / accuracy | final, live test, invoice+room verified | final | - | intact | MET |

## Verdict and honest trade-offs

- **Token target met:** total tokens fell 79.0% (541,908 fewer), driven by cached (-85.4%)
  and input (-74.8%) reduction. The one-tool prompt is doing its job.
- **Step target missed:** 13 steps versus the 3-6 target. The model used 12 `code.run`
  calls instead of one comprehensive script, so the per-step menu win did not collapse the
  step count as far as designed.
- **Reasoning rose 208.1%** (31,398 vs 10,190) and wall time rose 65.9%. Code Mode trades
  latency and reasoning for far fewer prompt tokens; that is a real cost, not a rounding
  artifact.
- **Completion and accuracy held:** the run sealed final with a real generated controller,
  a live Node test (res-1, 3 nights x 120 = 360), check-in/check-out, paid invoice and an
  available room, and exactly one rescan.
- **Keep it opt-in:** `toolMode` still defaults to `mcp`. The evidence supports an
  experimental mode, not a default change.
- **Recommended tuning:** put the manifest/namespace hints in the prompt (or guidance) so
  the model stops probing; improve codegen parity so the wrapper/stub fallback does not
  need a manual TypeScript write; re-run after Scout3 step-count fixes.

## Drift found during verification

Recorded as D-67 in `docs/drift.md` (append-only). Still open/accepted after critic
remediation: MCP JSON-RPC carries no mode/access (so `code.run` over JSON-RPC defaults to
the scope mode and full access), the host-lane Node permission model cannot restrict
network (defense-in-depth guards only), and the A/B codegen stub fallback required a manual
TypeScript write (codegen parity debt). Fixed in remediation: the literal
`permission_unavailable` outcome now fails closed when no UI SSE stream is attached, and
the `fnscope mcp` stdio front-end exposes only `code.run` when the server catalog is
code-only. Other critic hardening (heap cap, process/network-global guards, process-tree
kill, startup-only flag retry, TypeScript flag below 23.6, tail-plus-failure call log,
trace fields, one final coordinator rescan per filesystem mutation) is covered by unit
tests.
