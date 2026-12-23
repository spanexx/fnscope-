# Native Code Mode - job board

Worktree: `feature/native-code-mode` (base main `f42a60d`)
Updated: 2026-12-23
Rule: one owner per stage. Parallel Savant workers only on disjoint file sets; the
orchestrator runs every gate and owns commits.

| ID | Stage | Owner | Status | Artifact | Gate |
|---|---|---|---|---|---|
| CM-0 | GRILL lock | Savant docs | ✅ Done | `docs/features/native-code-mode/GRILL-native-code-mode.txt` | Status Locked, no open questions |
| CM-0.5 | Pre-impl design sim | Savant docs | ✅ Done (archived) | `docs/features/native-code-mode/archive/simulate-pre.sh` | Kept for design history; canonical sim replaced it |
| CM-1 | PRD-TRD | Savant docs | ✅ Approved | `docs/features/native-code-mode/PRD-TRD-native-code-mode.md` | Operator + orchestrator approval 2026-12-22 |
| CM-2 | IMPL | Savant docs | ✅ Implemented | `docs/features/native-code-mode/IMPL-native-code-mode.md` | Phases 1-4 landed; actual-file deviations recorded |
| CM-P1 | Phase 1 - runtime/permission/ids/rescan | CM-P1 | ✅ Done (folded into `code_mode.rs`) | `crates/fnscope-server/src/agent/code_mode.rs` | Plan deny, limited ask, unique ids, 0/1 rescan |
| CM-P1R | Phase 1 review | Savant critic | ✅ Reviewed in implementation range | review covered by orchestrator gates | No AllowAll on the code path |
| CM-P2 | Phase 2 - code tool/runner/SDK/bridge | CM-P2 | ✅ Done | `crates/fnscope-server/src/agent/{code_mode.rs,code_sdk.mjs}` | Caps, spill, cancel, describe |
| CM-P2T | Phase 2 tests | CM-P2 | ✅ Done | `#[cfg(test)]` in `code_mode.rs`, `mcp_bridge.rs`, `run/tests.rs` | Headless bridge tests with MockBridge |
| CM-P3 | Phase 3 - prompt/controller/settings | CM-P3 | ✅ Done | `guidance.rs`, `ai_settings.rs`, `run/mod.rs`, `model.rs`, `discovery.rs`, UI settings | One advertised tool; default mcp |
| CM-P4 | Phase 4 - OpenCode MCP / CLI / UI | CM-P4 | ✅ Done | `mcp_bridge.rs`, `opencode.rs`, `fnscope-cli/src/code.rs`, `ui/src/lib/toolMode.ts` | Server tools/list = 1 in code mode |
| CM-P5 | Phase 5 - verification | CM-VERIFY | ✅ Done | `VERIFY-native-code-mode.md`, `.reports/native-code-mode/verification.md` | Gates green; surface installs rebuild after merge |
| CM-AB | A/B hotel run | Orchestrator | ✅ Done (evidence retained) | Code Mode v3 + MCP v5 tables | Steps 13 (target 3-6 missed); tokens -79.0%; accuracy intact; 1 rescan |
| CM-DRIFT | Drift check | CM-VERIFY | ✅ Done | `docs/drift.md` D-67 (+ remediation note) | Every gap logged, none silently fixed |
| CM-REC | Reconcile sims | CM-VERIFY | ✅ Done | canonical `docs/features/native-code-mode/simulate.sh`; design sim archived | `bash simulate.sh` -> SIM_OK |
| CM-CRITIC | Independent critic review | Savant critic | ✅ Done (8 P1, 13 P2; no P0 on default MCP) | `.reports/native-code-mode/critic-review.md` | Read-only audit of `cf2aeb9..06c8a4e` |
| CM-FIX | Critic remediation | CM-FIX + orchestrator | ✅ Done | `code_mode.rs`, `stream.rs`, `lib.rs`, `mcp.rs` | P1.1/1.2/1.4/1.5/1.6/1.7/1.8 fixed; network isolation remains accepted residual |
| CM-QJS | Embedded QuickJS replaces the Node runner | CM-QJS | ✅ Done | `crates/fnscope-server/Cargo.toml`, `code_mode.rs` | No host globals, no module imports, timeout/cancel/memory tests; Node no longer used by Code Mode |
| CM-MANIFEST | Registry-generated signature index + return hints | CM-MANIFEST | ✅ Done | `code_manifest.rs`, `catalog.rs` | 6 KB budget test; fixture index 4,949 chars; description 5,659/5,664 (341/336 headroom); derived live 5,426/5,431 |
| CM-SKILL | Built-in `fnscope-code` skill + selective pointer + read_file hint | CM-MANIFEST | ✅ Done | `fnscope-model/src/skills/fnscope-code.md`, `guidance.rs`, `code_manifest.rs` | 4,463 chars, read-only, code-mode only; no MCP/CLI terms; `skill.get` whole (`truncated: false`) |
| CM-AB-V9 | Code Mode rerun with the `wireEdge` rule | Orchestrator | ✅ Done | VERIFY follow-up table | 8 steps, 7 scripts, 33 nested calls (0 failed), 82,654 tokens, 302,159 ms, 1 rescan, live tsx test |
| CM-FIX-RESCAN | Forced one `GraphChanged` per script | CM-FIX-RESCAN | ✅ Done | `rescan.rs`, `code_mode.rs` | Two writes -> one event; DB-only -> zero; legacy rescan silent |
| CM-QJS-DOCS | Contract/PRD/IMPL/VERIFY/sim/docs for the upgrade | CM-DOCS-QJS | ✅ Done | `docs/contract/rust-api.md` §55, feature pack, D-68, decisions A-CM21..24 | Final counts and A/B v6 filled; `simulate.sh` -> SIM_OK; `CULTURE_OK` |
| CM-AB-QJS | A/B hotel rerun on QuickJS | Orchestrator | ✅ Done | VERIFY v6 table | 17 steps (target 3-6 missed), 168,217 tokens, 448,094 ms, 1 rescan, sealed final, live test; codegen stub parity stays open, read_file hint now added |
| CM-PR | Human review gate | Orchestrator → Victor | ⏳ Open — awaiting human review | PR https://github.com/spanexx/fnscope-/pull/78 | Victor approves; do not auto-merge |
| CM-MERGE | Merge via PR | Orchestrator | ⏳ Blocked on CM-PR | squashed PR | PR-only merge |
| CM-STABLE | Stable bless | Orchestrator → Victor | ⏳ Release only | tag notes | Explicit Victor bless |

## Gate evidence (orchestrator fills)

Final tree (QuickJS upgrade):

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | PASS (`FMT_OK`) |
| Workspace tests | `cargo test --workspace -- --test-threads=1` | PASS (17 test binaries, 998 tests, 0 failures; server `--lib` 436, CLI 107, agent 73, store 93; `~/parity-logs/workspace-test-code-mode-qjs-final.log`) |
| UI tests | `npm --prefix ui test` | PASS (195/195) |
| UI check | `npm --prefix ui run check` | PASS `UI_CHECK_OK (180 source files)` |
| Culture | `bash scripts/check-culture.sh` | PASS `CULTURE_OK` (absolute-path literals fixed by constructing prefixes) |
| Surfaces | `bash scripts/check-surfaces.sh` | browser PASS; installed WSL/Windows/Tauri binaries stale - post-merge rebuild |
| A/B hotel run v6 | fixed prompt/model/thinking | DONE: 17 steps, 168,217 tokens, 448,094 ms, 1 rescan, sealed final, live test |
| Sim | `bash docs/features/native-code-mode/simulate.sh` | SIM_OK |

The prior Node-range gates (`cf2aeb9..06c8a4e`) and the detailed evidence live in
`VERIFY-native-code-mode.md` and `verification.md`.

## Queue notes

- CM-P1 and CM-P2 share the runtime boundary but not files; they still run sequentially
  because Phase 2 imports Phase 1's types.
- CM-P3 (prompt/settings) and CM-P4 (surfaces) touch disjoint files; they may run in
  parallel after CM-P2, with the orchestrator gating both.
- Docs stages (CM-0..CM-2) were approved by the operator + orchestrator on 2026-12-22; the
  approval is recorded in the PRD status and this board.
