# Native Code Mode - job board

Worktree: `feature/native-code-mode` (base main `f42a60d`)
Updated: 2026-12-22
Rule: one owner per stage. Parallel Savant workers only on disjoint file sets; the
orchestrator runs every gate and owns commits.

| ID | Stage | Owner | Status | Artifact | Gate |
|---|---|---|---|---|---|
| CM-0 | GRILL lock | Savant docs | ✅ Done | `docs/features/native-code-mode/GRILL-native-code-mode.txt` | Status Locked, no open questions |
| CM-0.5 | Pre-impl design sim | Savant docs | ✅ Written / operator run pending | `docs/features/native-code-mode/simulate-pre.sh` | Operator runs it and signs off |
| CM-1 | PRD-TRD | Savant docs | 🔄 Draft in review | `docs/features/native-code-mode/PRD-TRD-native-code-mode.md` | Orchestrator approves |
| CM-2 | IMPL | Savant docs | 🔄 Draft in review | `docs/features/native-code-mode/IMPL-native-code-mode.md` | Orchestrator approves phase order |
| CM-P1 | Phase 1 - ScopeToolRuntime | Savant impl (runtime) | ⏳ Blocked on IMPL approval | `crates/fnscope-server/src/agent/runtime.rs` and permission/MCP call path | Plan deny, limited fail-closed, unique ids, 0/1 rescan |
| CM-P1R | Phase 1 review | Savant critic | ⏳ Pending | review note | No AllowAll on the code path |
| CM-P2 | Phase 2 - code tool/runner/SDK/bridge | Savant impl (code) | ⏳ Blocked on CM-P1 | `crates/fnscope-agent/src/code.rs`, `crates/fnscope-server/src/agent/code/`, `runner/code.rs` | Manifest == catalog, caps, spill, cancel |
| CM-P2T | Phase 2 tests | Savant impl (tests) | ⏳ Blocked on CM-P2 | `#[cfg(test)]` beside each module | Headless end-to-end with MockBridge |
| CM-P3 | Phase 3 - prompt/controller/settings | Savant impl (prompt) | ⏳ Blocked on CM-P2 | `guidance.rs`, `ai_settings.rs`, `run/mod.rs`, UI settings | Exactly one advertised tool; default mcp |
| CM-P4 | Phase 4 - OpenCode MCP / CLI / UI row | Savant impl (surfaces) | ⏳ Blocked on CM-P3 | `mcp_bridge.rs`, `opencode.rs`, CLI, `ui/src` | tools/list = 1 in code mode |
| CM-P5 | Phase 5 - verification | Savant verify | ⏳ Blocked on CM-P4 | VERIFY evidence + A/B table | fmt, workspace tests, UI, culture, surfaces |
| CM-AB | A/B hotel run | Orchestrator | ⏳ Blocked on CM-P5 env | measurement table | 3-6 steps, accuracy intact, one rescan |
| CM-DRIFT | Drift check | Savant review | ⏳ Blocked on CM-AB | drift report | Every gap fixed or logged |
| CM-REC | Reconcile sims | Savant docs | ⏳ Blocked on CM-DRIFT | canonical `simulate.sh` | Pre sim archived/removed |
| CM-PR | Human review gate | Orchestrator → Victor | ⏳ Blocked on CM-REC | PR URL + agent-notify event | Victor approves |
| CM-MERGE | Merge via PR | Orchestrator | ⏳ Blocked on CM-PR | squashed PR | PR-only merge |
| CM-STABLE | Stable bless | Orchestrator → Victor | ⏳ Release only | tag notes | Explicit Victor bless |

## Queue notes

- CM-P1 and CM-P2 share the runtime boundary but not files; they still run sequentially
  because Phase 2 imports Phase 1's types.
- CM-P3 (prompt/settings) and CM-P4 (surfaces) touch disjoint files; they may run in
  parallel after CM-P2, with the orchestrator gating both.
- Docs stages (CM-0..CM-2) are complete only when the orchestrator approves; the board does
  not self-approve.
