# IMPL: Native Code Mode

**Slug:** native-code-mode
**Status:** Implemented (Phases 1-4) and upgraded to an embedded QuickJS runtime on 2026-12-23;
Phase 5 verification docs written, workspace gates rerun by the orchestrator, A/B v6 complete
**Date:** 2026-12-22 (implementation status added 2026-12-23; QuickJS upgrade 2026-12-23)
**PRD-TRD:** [PRD-TRD-native-code-mode.md](PRD-TRD-native-code-mode.md)
**GRILL:** [GRILL-native-code-mode.txt](GRILL-native-code-mode.txt)

## Phase Plan

**Before Phase 1:** no new external dependency was planned for the Node design. The QuickJS
upgrade (2026-12-23) added `rquickjs`/`rquickjs-sys`; see Dependency Analysis below and
A-CM21 in the decision register.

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
- `crates/fnscope-server/src/agent/code_mode.rs` - `CodeTool`, `CodeRunHost`, the QuickJS
  worker/bridge and `code_run_spec()` (as shipped; the planned `code/{mod,runtime,bridge}.rs`
  split did not survive).
- `crates/fnscope-server/src/agent/code_manifest.rs` - generated signature index + return hints.
- `crates/fnscope-server/src/agent/code_sdk.mjs` - proxy SDK prelude.
- `crates/fnscope-server/src/rescan.rs` - `rescan_code_batch` (forced one `GraphChanged`).

**Verify:**
- [ ] manifest names equal the registry catalog (one test, no hand list).
- [ ] `fnscope.blueprint.upsertSchema` reaches `UpsertSchemaTool`; `describe` returns the exact
  catalog schema.
- [ ] `CodeRunResult` has no nested JSON; call log carries name/ok/summary.
- [ ] max-calls and output spill produce `code_limit`/spill metadata.
- [ ] cancel interrupts the QuickJS loop and returns a partial log.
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
- [ ] `tools/list` length 1 in code mode; the full legacy list for mcp/both; 0 for cli.
- [ ] CLI code posts one `code.run` and prints value + log.
- [ ] UI test covers row collapse/expand and the Code badge (row still not delivered).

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
  with 18/47/685,697/10,190/310.6s; target 3-6 steps. **Measured on QuickJS v6:** 17 steps,
  16 `code.run`, 53 nested calls, 168,217 total / 28,931 reasoning tokens, 448,094 ms, 1 rescan,
  sealed final with a live test. The step target is still missed; the retained Code Mode v3
  table is prior Node-runtime evidence.
- [ ] Critic review: permissions, sandbox escape, hidden JSON in history, default unchanged.
- [ ] Drift check via sub-agent; every gap fixed or logged.

**Blocked by:** Phase 4 and the A/B environment.

## Implementation Status / Actual Files (2026-12-23)

Branch `feature/native-code-mode`, implementation commits `cf2aeb9..06c8a4e`
(`9401dfb` UI setting, `00469db` code tool/SDK, `872fb3b` embedded UI assets,
`06c8a4e` one-tool MCP + CLI). The QuickJS upgrade sits on top of that range in the working
tree (not yet committed; the orchestrator owns the commit). A/B evidence and the detailed
report live in [VERIFY-native-code-mode.md](VERIFY-native-code-mode.md) and
`.reports/native-code-mode/verification.md`.

| Phase | Status | Actual location |
|---|---|---|
| 1 - runtime/policy/ids/rescan | Implemented, folded into the code tool module | `crates/fnscope-server/src/agent/code_mode.rs` (`CodeRunHost`, `CodeEntryGate`, `ApprovedGate`, `RunClock`, QuickJS worker); `rescan.rs` (`rescan_code_batch`); `permission.rs` already owned plan/limited policy |
| 2 - code tool/runtime/SDK/index/caps | Implemented | `crates/fnscope-server/src/agent/{code_mode.rs,code_sdk.mjs,code_manifest.rs}` |
| 3 - prompt/controller/settings | Implemented | `guidance.rs` (`ToolMode::Code` + `code_interface`), `ai_settings.rs` (`"code"` in `TOOL_MODES`), `run/mod.rs`, `model.rs`, `controller/discovery.rs`, `ui/src/lib/{toolMode,types}.ts`, `ui/scripts/test-lib.mjs` |
| 4 - MCP/CLI/UI | Implemented | `mcp_bridge.rs`, `opencode.rs`, `crates/fnscope-cli/src/{code.rs,cli.rs,main.rs,tool.rs}`, `ui/src/lib/toolMode.ts` |
| 5 - verification | Docs written; final gates green (format, 998 tests, UI 195/195, UI check, culture); surfaces post-merge; A/B v6 complete | this file, `VERIFY-native-code-mode.md`, `.reports/native-code-mode/verification.md` |

### QuickJS upgrade (2026-12-23)

The runtime was replaced after the Node range above. `rquickjs 0.15.0`
(`default-features = false, features = ["std"]`) plus a direct `rquickjs-sys 0.15.0` embeds
QuickJS-NG; the loader feature is off, there is no module loader and no `futures`. A C
compiler (`cc`) is required at build time. Node is no longer used by Code Mode (it remains
for `workspace.invokeFn` in `runner/node.rs`).

- `code_mode.rs` runs each script on a dedicated `fnscope-code` thread (8 MB native stack).
  The QuickJS `Runtime` gets a 256 MB memory limit (JS heap + ArrayBuffer), a 1 MB JS stack
  and an interrupt handler wired to the 120 s clock (paused during approvals) and
  `CancelToken`; tests cover cancel, timeout and a memory bomb.
- Only `__fnscope_call(name, argsJson)` and `__fnscope_log(text)` are installed as host
  globals. `sandbox_exposes_no_host_globals` proves `process`, `fetch`, `WebSocket`,
  `EventSource`, `require` and `Buffer` are undefined; `node_module_imports_are_rejected`
  proves `node:http`/`node:fs` cannot load.
- `code_manifest.rs` generates the typed signature index from
  `ToolRegistry::specs()` (namespace-sorted, exact top-level keys, nested depth 2, 12 props,
  `[mut]`/`[ui]` markers, return hints `->{...}` from `return_hint(name)`). On the 62-tool
  test registry the index is 4,949 chars; the full description is 5,659 (build) / 5,664
  (plan) chars against the 6,000-char budget (341 and 336 chars of headroom). Applying the
  current manifest to the captured v6 catalog gives 5,426 build / 5,431 plan (derived, not a
  new server render: 4,716-char index, 708 chars of preamble+rules). The legend is
  `str=string bool=boolean num=number obj=object`.
- The `code.run` description carries cross-tool rules, a selective pointer to the built-in
  `fnscope-code` skill and the index; the canonical chaining recipe moved into that skill
  (`crates/fnscope-model/src/skills/fnscope-code.md`, 4,463 chars, read-only, surfaced only in
  code mode) together with QuickJS limits, exact return shapes and gotchas.
  `workspace.read_file` now carries the return hint `->{path,text,truncated}`.
- `rescan_code_batch` forces one `GraphChanged` per script even when the tree is already
  current; two writes publish one event and DB-only work publishes none.
- `language` is `javascript` only: `parse_code_args`, the CLI and its help reject
  TypeScript.
- The code-mode prompt in `model.rs` omits the capability directory and `Callable now`, and
  stays under 2,500 chars (test).

### Correction (2027-01-02): bounded warm REPL pool

- `code_repl.rs` now delegates its worker map to `code_repl/pool.rs`: at most 4 warm
  workers, a 10-minute idle TTL enforced by `recv_timeout`, and LRU eviction (idle first,
  dropping the sender so the worker thread and QuickJS runtime exit). `shutdown_all`,
  `evict_session`, and `evict_project` are called from `EngineRegistry::shutdown_all`,
  session reset, watcher reset, and project removal.
- `put_repl_snapshot` rejects snapshots above `MAX_REPL_SNAPSHOT_BYTES` (512 KiB); the
  worker skips oversized snapshots with a `code.repl_snapshot` trace and restore skips
  legacy oversized rows. `reset_assistant_focus`,
  `delete_assistant_session_for_owner`, and `forget` delete all engine snapshots for the
  affected assistant session; `delete_repl_snapshots_for_session` is the public helper.
- Tests: pool bound/idle/LRU/shutdown/eviction unit tests, REPL oversized-snapshot warm
  test, store cap/reset/delete/forget tests, and server lifecycle tests for session reset,
  watcher reset, and project removal.

### Deviations from the planned file layout

- **Phase 1 runtime is folded into `code_mode.rs`, not `agent/runtime.rs`.** There is no
  `code/{mod.rs,runtime.rs,bridge.rs}` split and no shared `ScopeToolRuntime` type by that name;
  `CodeRunHost` owns the permission gate, call log, rescan flag and the in-process QuickJS
  bridge in one module. `ServerPermission` was reused rather than rewritten.
- **No `crates/fnscope-agent/src/code.rs`.** The pure types (`CodeArgs`, `ScriptOutcome`) and
  the `CodeLimits` constants live in `code_mode.rs`; `fnscope-agent` is unchanged.
- **The SDK is `code_sdk.mjs`, not `sdk.js`**, and it is a plain non-module prelude
  (`globalThis.__fnscopeCreateSdk`) that shapes the synchronous `__fnscope_call` bridge into a
  proxy API with `FnscopeError`, not a generated nested object tree. The old newline-delimited
  `@CALL`/`@RESP`/`@RESULT` stdio protocol was removed with the Node runtime.
- **`code_run_spec()` lives in `code_mode.rs`**, not `catalog.rs`; the catalog remains the source
  of the nested registry.
- **The built-in loop, the MCP bridge and the CLI are the code entry points.** `run/mod.rs`
  registers `CodeTool` for the built-in loop; `mcp_bridge::list_tools` narrows the HTTP MCP
  endpoint to `code.run`; `fnscope code` posts the same tool through the REST dispatcher as a
  thin HTTP client (no embedded JS). The `fnscope mcp` stdio front-end exposes only `code.run`
  when the active server catalog is code-only; legacy mcp/cli/both lists still merge as before.
- **Permission behavior now matches PRD-TRD §5.** Plan denial, limited-access asking through
  the nested call id, the 600 s cap with the script clock paused, and the fail-closed
  `permission_unavailable` outcome when no SSE client is attached are all implemented and
  tested (`limited_access_without_a_live_ui_fails_closed_as_permission_unavailable`).
- **UI code row:** `cf2aeb9..06c8a4e` contains no `ui/src/assistant/` change, so the planned
  expandable nested-call row was not delivered in this range; the trace data (`code.start`,
  `code.call`, `code.finish`) is recorded server-side. `ui/src/ai/AiSettingsDialog.tsx` needed no
  change because it already renders the `TOOL_MODES` list from `toolMode.ts`.

## Test Strategy

Rust unit tests live beside the code (`#[cfg(test)]` in
`crates/fnscope-server/src/agent/{code_mode.rs,code_manifest.rs}`, plus `mcp_bridge.rs`,
`model.rs`, `run/tests.rs`, `opencode.rs`, `ai_settings.rs`, `rescan.rs` and
`crates/fnscope-cli/src/code.rs`). The QuickJS tests build a real embedded runtime over a temp
workspace (`CodeHarness`) and need no network: sandbox globals, module rejection, plan/limited
permissions, cancel/timeout/memory caps, the nested-call cap, spill, bounded logs and the
forced single rescan. Manifest tests assert the 6 KB budget and the nested shapes. Settings
tests follow `ai_settings.rs`; UI logic follows `ui/scripts/test-lib.mjs`. The A/B run is
manual and recorded in VERIFY (QuickJS v6 complete). The final workspace run was 17 test
binaries, 998 tests, 0 failures (server `--lib` 436, CLI 107, agent 73, store 93); UI 195/195
and `UI_CHECK_OK (180 source files)`.

The canonical post-implementation simulation is `bash docs/features/native-code-mode/simulate.sh`
(offline, prints `SIM_OK`). The pre-implementation design sim is archived at
`archive/simulate-pre.sh`; it is kept for the design history and is not the current contract.

## Dependency Analysis (opensrc)

- **Name/version:** `rquickjs 0.15.0` with `default-features = false, features = ["std"]`,
  plus a direct `rquickjs-sys 0.15.0` pin (both in `crates/fnscope-server/Cargo.toml`).
- **License:** MIT.
- **Maintenance:** maintained Rust bindings to QuickJS-NG; pinned at 0.15.0 to stay on the
  patched engine (RUSTSEC-2026-0709 is avoided at 0.15.0 or newer).
- **Why:** embedded JavaScript with a hard memory cap, a stack cap and an interrupt handler -
  no child process, no stdio protocol and no host filesystem/network surface for the script.
- **Alternatives rejected:** keeping the Node child process with permission flags (host
  network surface and a stdio bridge); Boa (pure Rust, but heavier for this embed); evaluating
  model JS in the host context with no engine boundary.
- **Call pattern:** `Runtime::new()`, `set_memory_limit`, `set_max_stack_size`,
  `set_interrupt_handler`, `Context::full`, `ctx.eval` for the SDK prelude and wrapper,
  `Function::new` for the two bridge globals, then a manual job-queue pump. Requires `cc` at
  build time.
- Node 22+ and Docker/Podman already exist; Node remains only for `workspace.invokeFn`.

## Rollout

Opt-in: `toolMode` defaults to `mcp`; `code` appears as experimental in AI Settings. MCP/CLI/
Both sessions are untouched and switching back restores the MCP session. Merge and stable stay
human gates; the QuickJS A/B rerun lands before any default change.

## Accepted Constraints

- **Embedded engine, not a hard OS sandbox:** QuickJS exposes no host globals and is bounded by
  a memory cap, a stack cap and an interrupt handler, but the engine still runs in the server
  process. The security claim is "the script holds no authority", not "the process is
  isolated".
- **C toolchain:** every build lane needs `cc` because QuickJS is compiled from source.
- **No WorkspaceSync in main:** rescan coalescing is the `needs_rescan` flag plus one
  `rescan_code_batch` call, not a new sync subsystem.
- **JavaScript only:** TypeScript is rejected, not stripped.
- **Node for `workspace.invokeFn` only:** `runner/node.rs` is unchanged.
- **One script per step:** parallel scripts are out of scope.

## Risk Notes

- Permission bypass via nested calls is the top risk; the host gate is the only authority.
- The engine runs on a joined worker thread, so the host lock can never wait on the script.
- The signature index is registry-driven with 341 (build) / 336 (plan) chars of headroom;
  adding external MCP tools to the registry can overflow the 6 KB budget and force
  prose/type trimming. The recipe now lives in the `fnscope-code` skill so the description
  keeps that headroom, and `workspace.read_file` has its `->{path,text,truncated}` hint.
- The A/B numbers depend on the provider/model staying fixed; record the exact model string.
  The QuickJS v6 run is recorded; it does not beat the Node step count.
- The pinned engine version is a supply-chain surface: keep `rquickjs`/`rquickjs-sys` on a
  patched 0.15.x and rerun the sandbox tests after any bump.
