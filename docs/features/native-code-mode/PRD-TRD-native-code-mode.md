# PRD-TRD: Native Code Mode

**Slug:** native-code-mode
**Status:** Approved (operator approval + orchestrator), 2026-12-22
**Date:** 2026-12-22
**GRILL:** [GRILL-native-code-mode.txt](GRILL-native-code-mode.txt)
**Contract:** `docs/contract/rust-api.md` (new section at implementation)

## Why This Exists

The assistant chooses from the full fnscope catalog: 59 MCP tool schemas plus the capability
directory. That is ~20KB of prompt before the task is read, paid on every step, and it invites
one model step per call. The hotel hospitality run took 18 steps and 47 calls for 685,697
tokens; the old MCP arm took 20 steps / 771,737 and the CLI arm 35 / 1.235M.

Most of that traffic is not thinking: it is the model reading one nested JSON result, picking
the next single call, and repeating. A five-entity blueprint costs dozens of round trips.

Code Mode changes the unit of work to one short program. The model gets only `code.run` and
writes JS/TS against a `fnscope` SDK; the host executes every call through the same registry,
permissions, UI bridge, tracer and rescan coordinator, and returns only the script's return
value plus a call log. Intermediate JSON stays in the host.

## Behavioral Spec
### 1. Enable Code Mode
**Given** Tool mode is `MCP` (default), with `CLI` and `Both` also available
**When** the operator selects `Code` and saves
**Then** `ai.json` stores `toolMode: "code"`, the next turn opens a fresh `opencode-code`
session, MCP/CLI sessions stay intact, and the assistant shows a `Code` badge.
### 2. One script builds the hotel hospitality flow
**Given** Code Mode, build mode, full access, the hotel prompt
**When** the model sends one `code.run`
**Then** 10 nested calls run (3 schemas, 2 drafts, 4 edges, generate, live invoke); the model
sees `{ schemaIds, draftIds, generated: true, verified: true }` plus a 10-line log, not the
nested JSON; the blueprint holds 3 schemas/2 drafts/4 edges; exactly one rescans ran.
### 3. Describe on demand
**Given** the model is unsure of an argument shape
**When** the script awaits `fnscope.describe('blueprint.upsertDraft')`
**Then** the exact catalog schema returns inside the script (never as a model message), the
next call validates against it, and no directory was injected into the prompt.
### 4. Plan mode denies mutation
**Given** plan mode
**When** the script calls `fnscope.blueprint.upsertSchema(...)`
**Then** the call resolves to a `permission` observation, no store write happens, reads still
succeed, and the script may catch it and return a written plan.
### 5. Limited access asks a human
**Given** limited access and a live UI
**When** a script calls a mutating method
**Then** one prompt carries the nested call id; `once` proceeds, `always` remembers, `reject`
fails only that call; with no live UI it fails closed as `permission_unavailable`.
### 6. Cancel kills the script tree
**Given** a running script
**When** the operator cancels
**Then** the Node process tree is killed, the scope seals `cancelled`, and the partial call log
survives in the trace.
### 7. Rescan coalescing
**Given** a script that writes source and edits the blueprint
**When** it finishes
**Then** exactly one rescan runs; a DB-only script (schemas, drafts, edges, plans) runs none.
### 8. Caps and spill
**Given** a script that loops or prints too much
**When** it exceeds max calls, wall time, memory or output
**Then** it fails with a typed `code_limit` error and the log so far; oversized output is
spilled under `fnscope-spill/<scope>/` with a path and head/tail preview.
### 9. Trace and UI
**Given** a completed script
**Then** the trace holds `code.start`, one `code.call` per nested call and `code.finish`, and
the assistant shows one code row that expands into the call list.
### 10. OpenCode one-tool endpoint
**Given** `toolMode: code`
**When** OpenCode requests `tools/list`
**Then** exactly one tool, `code.run`, returns on the same MCP URL, with no `fnscope_*` name.
### 11. Fallback
**Given** Code Mode active
**When** the operator switches back to `MCP`
**Then** the original MCP engine session is restored unchanged and the full catalog returns.

## Simulation Contract

The design sim prints every scenario offline; the post-impl sim runs the same list against the
real code and may diverge only where this document is updated.

```bash
# 1 settings: tool_mode=code round-trips; mcp/cli/both unchanged; default mcp
# 2 hotel: one visible tool; 10 calls logged; model sees value+log only; rescans=1
# 3 describe: one schema named blueprint.upsertDraft; zero directory blocks
# 4 plan: FNSCOPE_TURN_MODE=plan -> ok:false kind=permission; store unchanged
# 5 limited: prompt code:<scope>:<n>; once ok; reject error; no UI -> permission_unavailable
# 6 cancel: sealed cancelled; node tree gone; finished code.call entries kept
# 7 rescan: source batch=1; blueprint-only batch=0
# 8 caps: infinite loop -> code_limit at 200 calls; 1MB stdout -> truncated+spillPath
# 9 trace: code.start, code.call x N, code.finish; UI row expands to N calls
# 10 MCP: tools/list length 1 (code), 59 (mcp/both), 0 (cli)
# 11 fallback: mcp session id unchanged; 59 schemas again
```

## Technical Design
### Data Models

Settings (`ai_settings.rs`): `TOOL_MODES` gains `"code"`; `tool_mode` keeps its `"mcp"` serde
default, so old files and legacy sessions are unchanged.

Code mode (`crates/fnscope-agent/src/code.rs`, pure):

```rust
/// One model-authored script.
pub struct CodeRunArgs { pub script: String, pub language: Option<CodeLanguage> } // Js | Ts
/// One nested registry call, as the model sees it.
pub struct CodeCall { pub call_id: String, pub tool: String, pub ok: bool,
                      pub summary: String, pub duration_ms: u64 }
/// Model-facing envelope: never carries nested tool JSON.
pub struct CodeRunResult { pub ok: bool, pub value: Value, pub calls: Vec<CodeCall>,
                           pub stdout: String, pub error: Option<ToolError>,
                           pub duration_ms: u64 }
/// Hard bounds for one script.
pub struct CodeLimits { pub timeout_ms: u64, pub max_calls: usize,
                        pub max_output_chars: usize, pub max_memory_mb: u64 }
/// Name-only index generated from the catalog.
pub struct CodeManifest { pub tools: Vec<CodeTool> } // name + one-line description
```

The host authority (`crates/fnscope-server/src/agent/code/runtime.rs`):

```rust
/// The one authority for a script's nested calls.
pub struct ScopeToolRuntime {
    pub scope_id: String,        // execution scope, e.g. s2
    pub project_scope_id: String,
    pub mode: String,            // plan | build
    pub access: String,          // full | limited
    pub permission: ServerPermission,
    pub ui: Arc<dyn UiBridgeTransport>,
    pub tracer: Tracer,
    pub cancel: CancelToken,
    pub sync: CodeSync,          // rescan batch
    pub next_call: AtomicU64,
}
```

`CodeSync` tracks `source_touched`/`db_touched`; at script end it calls
`RescanCoordinator::rescan(&project_scope_id, "code")` at most once when source changed, never
for DB-only work. It is a minimal helper, not a claim that WorkspaceSync exists.
### API Contracts

**`code.run`** is the only advertised tool in code mode:

```json
{ "name": "code.run",
  "description": "Run one JS/TS script against the fnscope SDK. Use await fnscope.describe(name) before unfamiliar calls. return a small result; nested tool data stays in the host.",
  "parameters": { "type": "object",
    "properties": { "script": {"type":"string"}, "language": {"type":"string","enum":["js","ts"]} },
    "required": ["script"], "additionalProperties": false } }
```

**SDK:** each registry name is a nested method, generated from the manifest:

```js
const r = await fnscope.blueprint.upsertSchema({ schema: { name: 'Room', fields: [...] } });
const d = await fnscope.blueprint.upsertDraft({ draft: { name: 'checkIn', kind: 'function', ... } });
await fnscope.blueprint.wireEdge({ fnId: d.fnId, kind: 'reads', targetSchemaId: r.schemaId });
await fnscope.workspace.generateCode({ dryRun: false });
const test = await fnscope.workspace.invokeFn({ fnId: d.fnId, args: { room: '101' } });
return { schemaId: r.schemaId, draftId: d.fnId, verified: test.ok };
```

Helpers: `fnscope.describe(name)` (exact `ToolSpec`), `fnscope.list()` (manifest names),
`fnscope.log(value)` (bounded stdout); `fnscope.return` is plain `return`.

**Bridge (newline-delimited JSON-RPC over stdio):** script→host `tool.call {name,args}`,
`tool.describe {name}`, `tool.list {}`, `log {text}`; host→script correlated responses plus a
`cancel` notification. The host returns `{ok, summary, data}` bounded by `CodeLimits`, never a
raw observation.

**MCP:** when `tool_mode == "code"`, `mcp_bridge::list_tools` returns only `code.run` and
`tools/call` rejects other names; legacy modes keep the full list.
**CLI (optional):** `fnscope code --script FILE | --json -` posts one `code.run` through the
existing `/agent/tools/call` dispatcher and prints value + log.
**Trace stages:** `code.start` (bytes, limits), `code.call` (tool, id, ok, ms), `code.finish`
(ok, calls, duration, rescans, spill path).
### Dependencies

- **Node.js 22+** (MIT) - already required by `runner/node.rs`; no new runtime.
- **Docker/Podman** (Apache-2.0) - optional existing `FNSCOPE_SANDBOX` lane; adds
  `--network=none` when present.
- **No new Rust crate planned.** If a JS engine is later adopted: QuickJS (MIT) or Boa
  (MIT/Apache-2.0), recorded as future work. `opensrc` runs before any dependency is added.
### Architecture Notes

One module, one job:

```
crates/fnscope-agent/src/code.rs           protocol types, manifest, caps (pure, tested)
crates/fnscope-server/src/agent/code/
  mod.rs                                  CodeRunTool (ToolHandler), wiring
  runtime.rs                              ScopeToolRuntime + CodeSync
  bridge.rs                               stdio JSON-RPC host side
  sdk.js                                  thin SDK injected into the script
crates/fnscope-server/src/runner/code.rs   Node spawn: permission flags, clean env, scratch
crates/fnscope-server/src/agent/catalog.rs code_run_spec(); code mode advertises only it
crates/fnscope-server/src/agent/run/mod.rs build_registry branch for code mode
crates/fnscope-server/src/agent/guidance.rs code-mode prompt section
crates/fnscope-server/src/ai_settings.rs   "code" in TOOL_MODES
crates/fnscope-server/src/agent/opencode.rs ToolMode::Code + opencode-code session
crates/fnscope-cli/src/main.rs             optional `fnscope code`
ui/src/ai/AiSettingsDialog.tsx             Code segment + helper copy
ui/src/assistant/                         one code row, expandable calls
```

Data flow:

```
model --code.run(script)--> CodeRunTool
   runner/code.rs spawns node --permission --allow-fs-read=<scratch/runner>
                             --allow-fs-write=<scratch> (clean env)
   sdk.js --stdio JSON-RPC--> bridge.rs --> ScopeToolRuntime
       |- ServerPermission (plan / limited / ask)
       |- ToolDispatcher --> ToolRegistry (exact catalog handler)
       |- UiBridgeTransport (live screen/UI)
       |- Tracer (code.start / code.call / code.finish)
       |- CodeSync (0..1 rescan)
       `- unique code-<scope>-<n> ids
   --> CodeRunResult (value + call log + bounded stdout) --> one model observation
```

Security: the script gets no project path, provider key, fnscope token or inherited env. On the
host lane Node may still open sockets, so the residual network risk is documented and
mitigated by the optional `--network=none` container and by never placing credentials in the
script. Filesystem access is limited by Node's permission flags to the scratch script; the
project is reachable only through the host runtime.

Permissions: a bridge call blocks on `ScopeToolRuntime`, which asks `ServerPermission`. Plan
pre-denies mutating names before dispatch; limited access uses the existing pending-reply map
keyed by the nested call id, so `POST .../permissions/{call_id}` works unchanged; no live UI
means `permission_unavailable`. Cancel fires the token, notifies the bridge and kills the tree
through the existing bounded-exec path.

## Non-Goals

- Making Code Mode the default before the A/B run passes.
- Replacing or altering `mcp`, `cli` or `both`.
- Giving the script project filesystem access or any credential.
- Evaluating model JS inside the Rust process.
- Adding a container runtime or JS engine in this pack.
- Changing catalog semantics, schemas or handler behavior.
- Removing the capability directory for legacy modes.

## Out of Scope (Future)

- Embedded QuickJS/Boa runtime (drops the Node dependency).
- Persistent REPL state across turns; WASM isolation.
- TypeScript type-checking inside the runner (only stripping).
- Parallel or background `code.run` scripts.
- Per-call approval UI nested inside a code row.
- A code SDK for hosts other than fnscope.

## References

- GRILL-native-code-mode.txt - locked decisions
- docs/features/tool-mode-switch/ - the MCP/CLI/Both mode this extends
- docs/features/fnscope-agent/ - the ReAct loop and unified tool contract
- docs/contract/rust-api.md - tool registry and assistant contract
- crates/fnscope-server/src/agent/{catalog.rs,mcp_bridge.rs,run/mod.rs}
- crates/fnscope-agent/src/tool.rs
- crates/fnscope-server/src/runner/{node.rs,sandbox.rs,exec.rs}
- docs/drift.md - project-wide drift
