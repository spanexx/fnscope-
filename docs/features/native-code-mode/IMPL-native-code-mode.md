# IMPL: Native Code Mode

**Slug:** native-code-mode
**Status:** Draft (awaiting orchestrator approval)
**Date:** 2026-12-22
**PRD-TRD:** [PRD-TRD-native-code-mode.md](PRD-TRD-native-code-mode.md)
**GRILL:** [GRILL-native-code-mode.txt](GRILL-native-code-mode.txt)

## Phase Plan

**Before Phase 1:** no new external dependency is planned. If one is added (for example a JS
engine), run the `opensrc` skill first and fill Dependency Analysis below.

### Phase 1: shared ScopeToolRuntime (policy, ids, rescan, events)

**Build:**
- `crates/fnscope-server/src/agent/runtime.rs` - `ScopeToolRuntime`: permission gate, live UI
  bridge/scope, cancel token, tracer, unique `code-<scope>-<n>` ids, `CodeSync` (at most one
  `RescanCoordinator::rescan` per batch).
- `crates/fnscope-server/src/agent/permission.rs` - plan pre-deny for mutating names;
  limited-access ask with fail-closed `permission_unavailable`.
- `crates/fnscope-server/src/agent/mcp_bridge.rs`, `crates/fnscope-server/src/lib.rs` - stop
  dispatching the code path with `AllowAll`; reuse the runtime (A-CM14).
- `crates/fnscope-server/src/agent/trace.rs` - accept `code.*` stages.

**Verify:**
- [ ] plan mutating call denied, read allowed, no store row written.
- [ ] limited + no UI rejects `permission_unavailable`; reply route `once/reject` works.
- [ ] distinct ids; source batch rescans once; DB-only batch zero.
- [ ] `cargo test -p fnscope-server`.

**Blocked by:** nothing.

### Phase 2: code tool, runner, SDK, bridge, caps

**Build:**
- `crates/fnscope-agent/src/code.rs` - `CodeRunArgs`, `CodeCall`, `CodeRunResult`,
  `CodeLimits`, `CodeManifest::from_specs`, request/response types.
- `crates/fnscope-server/src/agent/code/{mod.rs,runtime.rs,bridge.rs,sdk.js}` - `CodeRunTool`,
  stdio JSON-RPC host, generated nested SDK.
- `crates/fnscope-server/src/runner/code.rs`, `runner/mod.rs` - Node 22+ with
  `--permission --allow-fs-read=<scratch/runner> --allow-fs-write=<scratch>`, clean env, no
  `child_process`, bounded exec, optional existing container sandbox.
- `crates/fnscope-server/src/agent/catalog.rs` - `code_run_spec()`.

**Verify:**
- [ ] manifest names equal the registry catalog (one test, no hand list).
- [ ] `fnscope.blueprint.upsertSchema` reaches `UpsertSchemaTool`; `describe` returns the exact
  catalog schema.
- [ ] `CodeRunResult` has no nested JSON; call log carries name/ok/summary.
- [ ] max-calls and output spill produce `code_limit`/spill metadata.
- [ ] cancel kills the process tree and returns a partial log.
- [ ] `cargo test -p fnscope-agent -p fnscope-server`.

**Blocked by:** Phase 1.

### Phase 3: built-in prompt, controller and settings

**Build:**
- `crates/fnscope-server/src/ai_settings.rs` - `"code"` in `TOOL_MODES` (default still `mcp`).
- `crates/fnscope-server/src/agent/guidance.rs` - code section: one tool, SDK shape,
  `describe` before unfamiliar calls, `return` a small result, plan/limited rules.
- `crates/fnscope-server/src/agent/run/mod.rs` - code mode registers only `code.run`; no
  capability directory / `Callable now` block.
- `crates/fnscope-server/src/agent/opencode.rs` - `ToolMode::Code`, session `opencode-code`.
- `crates/fnscope-agent/src/controller/mod.rs` - no per-call narration for code rows.
- `ui/src/ai/AiSettingsDialog.tsx`, `ui/src/lib/toolMode.ts`, `ui/scripts/test-lib.mjs` - Code
  segment, helper copy, fresh-session warning.

**Verify:**
- [ ] code-mode registry advertises exactly one spec: `code.run`.
- [ ] guidance has no 59-tool directory / `Callable now`; mentions SDK + describe.
- [ ] `code` round-trips; default stays `mcp`; legacy modes unchanged.
- [ ] `cargo test --workspace`, `npm --prefix ui test`, `UI_CHECK_OK`.

**Blocked by:** Phase 2.

### Phase 4: OpenCode one-tool MCP, optional CLI, UI code row

**Build:**
- `crates/fnscope-server/src/agent/mcp_bridge.rs` - code mode `tools/list` returns only
  `code.run`; `tools/call` rejects other names.
- `crates/fnscope-server/src/agent/opencode.rs` - the sidecar keeps the same MCP URL.
- `crates/fnscope-cli/src/main.rs` - optional `fnscope code --script FILE | --json -`.
- `ui/src/assistant/` - one code row, expandable nested calls, reused permission prompt.

**Verify:**
- [ ] `tools/list` length 1 (code), 59 (mcp/both), 0 (cli).
- [ ] CLI code posts one `code.run` and prints value + log.
- [ ] UI test covers row collapse/expand and the Code badge.

**Blocked by:** Phase 3.

### Phase 5: verification, measurement, critic gates

**Build:**
- No new code. Fill VERIFY evidence, the contract section, and the drift log if a doc-vs-code
  gap appears.

**Verify:**
- [ ] `cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`,
  `UI_CHECK_OK`, `CULTURE_OK`, `SURFACES_OK`.
- [ ] A/B hotel run on `opencode-go/subq-savant-1.4-free#max`, thinking max: record steps,
  calls, total/reasoning tokens, wall time, completion, accuracy, rescans, prompts. Compare
  with 18/47/685,697/10,190/310.6s; target 3-6 steps.
- [ ] Critic review: permissions, sandbox escape, hidden JSON in history, default unchanged.
- [ ] Drift check via sub-agent; every gap fixed or logged.

**Blocked by:** Phase 4 and the A/B environment.

## Test Strategy

Rust unit tests live beside the code (`#[cfg(test)]` in `fnscope-agent/src/code.rs`,
`agent/code/*`, `runtime.rs`, `runner/code.rs`). Each phase has one headless end-to-end test
with a `MockBridge` and a scripted SDK, no network. Settings tests follow `ai_settings.rs`; UI
logic follows `ui/scripts/test-lib.mjs`. The A/B run is manual and recorded in VERIFY.

## Dependency Analysis (opensrc)

No new external dependency is planned. Node 22+ and Docker/Podman already exist. If a JS
engine or JSON-RPC crate is added, run `opensrc` and record name/version, license,
maintenance, why, alternatives and call pattern here before Phase 2 closes.

## Rollout

Opt-in: `toolMode` defaults to `mcp`; `code` appears as experimental in AI Settings. MCP/CLI/
Both sessions are untouched and switching back restores the MCP session. Merge and stable stay
human gates; A/B evidence lands before any default change.

## Accepted Constraints

- **Host-lane network risk:** Node may open sockets without the container sandbox. Accepted for
  Phase 1 with clean env, no credentials and a documented risk; an embedded engine is future.
- **Node version:** code mode inherits the existing Node 22+ preflight.
- **No WorkspaceSync in main:** rescan coalescing is `CodeSync` over `RescanCoordinator`, not a
  new sync subsystem.
- **TypeScript:** stripped, never type-checked inside the runner.
- **One script per step:** parallel scripts are out of scope.

## Risk Notes

- Permission bypass via nested calls is the top risk; Phase 1 is reviewed before Phase 2.
- A bridge deadlock (script waiting, host waiting) must always have a timeout; test it.
- The 59-tool count is measured at runtime, not a constant; tests compare with the registry.
- The A/B numbers depend on the provider/model staying fixed; record the exact model string.
- If Node permission flags differ by platform, feature-detect and fall back to the container
  sandbox or a clear refusal - never run unconfined silently.
