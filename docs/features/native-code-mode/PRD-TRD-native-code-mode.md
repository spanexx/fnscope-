# PRD-TRD: Native Code Mode

**Slug:** native-code-mode
**Status:** Approved (operator approval + orchestrator), 2026-12-22; implementation upgraded to an
embedded QuickJS runtime on 2026-12-23 (see Implementation Update below and IMPL)
**Date:** 2026-12-22 (QuickJS upgrade noted 2026-12-23)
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
writes JavaScript against a `fnscope` SDK; the host executes every call through the same registry,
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
**Then** the QuickJS interrupt aborts the script, the scope seals `cancelled`, and the partial
call log survives in the trace.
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
# 3 index: signature index 4,949 chars; description 5,659 build / 5,664 plan (<=6,000);
#   captured v6 catalog + current manifest (derived): 5,426 / 5,431 (4,716 index + 708 prose);
#   return hints ->{...}, read_file ->{path,text,truncated}, "dryRun defaults true; false writes";
#   skill pointer to fnscope-code (4,463 chars) for multi-step work; recipe lives in the skill;
#   nested upsertSchema/upsertDraft/wireEdge fields visible; describe on demand
# 4 sandbox: process/fetch/WebSocket/EventSource/require/Buffer undefined; node imports
#   rejected; 256MB memory cap, 1MB JS stack, 8MB worker stack; timeout/cancel interrupt
# 5 language: enum javascript only; TypeScript rejected by server and CLI; CLI embeds no JS
# 6 permissions: plan kind=permission, store unchanged; limited prompt keyed by nested id,
#   once/always/reject, 600s cap, clock paused; no SSE -> permission_unavailable
# 7 rescan: two writes -> exactly 1 GraphChanged; DB-only -> 0; legacy no-op -> 0
# 8 caps: 120 calls -> code_limit; 100k script; 8k stdout tail; 2k log line; 4MB result;
#   16k inline -> truncated+fullChars+spillPath
# 9 trace: code.start, code.call x N (callId), code.finish; expandable UI row not delivered
# 10 MCP: tools/list length 1 in code mode (server and code-only stdio); legacy unchanged
# 11 prompt: <2,500 chars; no capability directory / Callable now; legacy byte-identical
# 12 fallback: mcp session id unchanged; the full catalog returns
# 13 A/B: QuickJS v6 = 17 steps / 168,217 total / 448,094 ms / 1 rescan; QuickJS+fnscope-code v8 = 9 / 136,586 / 546,702 ms; QuickJS+wireEdge rule v9 = 8 / 82,654 / 302,159 ms (33 nested, 0 failed); retained Node v3 = 13 / 143,789 / 515,346 ms; MCP v5 = 18 / 685,697 / 310,599 ms; MCP rerun v6 = 19 / 573,660 / 183,002 ms
```

## Technical Design
### Data Models

Settings (`ai_settings.rs`): `TOOL_MODES` gains `"code"`; `tool_mode` keeps its `"mcp"` serde
default, so old files and legacy sessions are unchanged.

Code mode (`crates/fnscope-server/src/agent/code_mode.rs`, with the manifest in
`code_manifest.rs`):

```rust
/// One model-authored script (shipped as the private `CodeArgs`).
pub struct CodeRunArgs { pub code: String, pub language: Option<String> } // javascript only
/// One nested registry call, as the model sees it.
pub struct CodeCall { pub call_id: String, pub tool: String, pub ok: bool,
                      pub summary: String, pub duration_ms: u64 }
/// Model-facing envelope: never carries nested tool JSON.
pub struct CodeRunResult { pub ok: bool, pub value: Value, pub calls: Vec<CodeCall>,
                           pub stdout: String, pub error: Option<ToolError>,
                           pub duration_ms: u64 }
/// Hard bounds for one script (constants in `code_mode.rs`).
pub struct CodeLimits { pub timeout_ms: u64, pub max_calls: usize,
                        pub max_output_chars: usize, pub max_memory_mb: u64 }
/// Signature index rendered on demand; there is no hand-maintained list.
pub struct CodeManifest { pub index: String } // code_manifest::signature_index(registry)
```

The shipped pure types are `CodeArgs` and `ScriptOutcome` inside `code_mode.rs`; there is no
`crates/fnscope-agent/src/code.rs` (IMPL records the deviation).

The host authority (design sketch; shipped as `CodeRunHost` in `code_mode.rs`):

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

The shipped host is `CodeRunHost` in `code_mode.rs` (registry, `ServerPermission` gate,
store, session/scope id, cancel token, tracer, run id, mode, call counter, call log,
`needs_rescan`, hard-stop reason, bounded stdout); there is no separate `ScopeToolRuntime` or
`CodeSync` type. At script end a successful filesystem mutation sets `needs_rescan`, and the
tool calls `RescanCoordinator::rescan_code_batch(&project_scope_id, "code")` exactly once.
That shares the legacy pipeline but forces one `GraphChanged` announcement even when the tree
is already current, so a script with two writes publishes one event and DB-only work
publishes none. Legacy `rescan` keeps its silent no-op (drift D-68 records the limits).

### API Contracts

**`code.run`** is the only advertised tool in code mode:

```json
{ "name": "code.run",
  "description": "Code Mode (build, `code.run` only): ... <rules, skill pointer + generated signature index>",
  "parameters": { "type": "object",
    "properties": { "code": {"type":"string"}, "language": {"type":"string","enum":["javascript"]} },
    "required": ["code"], "additionalProperties": false } }
```

`language` is optional (default `javascript`); `typescript` is rejected by both the server and
the CLI because the embedded runtime executes JavaScript only. The description is generated
from the live registry: a short intro, cross-tool rules (including a selective pointer to the
built-in `fnscope-code` skill), compact return hints and a typed signature index (4,949 chars
on the 62-tool test registry; 5,659 build / 5,664 plan chars for the whole description, budget
6,000; applying the current manifest to the captured v6 catalog gives 5,426 build / 5,431
plan, a derived figure with a 4,716-char index and 708 chars of preamble+rules).
`workspace.read_file` carries the return hint `->{path,text,truncated}`. The canonical recipe
lives in the read-only built-in `fnscope-code` skill (4,463 chars), not inline in `code.run`;
the skill covers QuickJS limits, exact return shapes and gotchas, and one copy-ready
one-script-per-phase workflow.

**SDK:** `code_sdk.mjs` is a plain prelude defining `globalThis.__fnscopeCreateSdk`; the
wrapper binds `fnscope` once:

```js
const r = await fnscope.blueprint.upsertSchema({ schema: { name: 'Room', fields: [...] } });
const d = await fnscope.blueprint.upsertDraft({ draft: { name: 'checkIn', kind: 'function', ... } });
await fnscope.blueprint.wireEdge({ fnId: d.fnId, kind: 'reads', targetSchemaId: r.schemaId });
await fnscope.workspace.generateCode({ dryRun: false });
const test = await fnscope.workspace.invokeFn({ fnId: d.fnId, args: { room: '101' } });
return { schemaId: r.schemaId, draftId: d.fnId, verified: test.ok };
```

The Proxy returns each call's `data` directly; failures throw `FnscopeError` with `.tool`,
`.kind`, `.message`, `.summary`, `.hint`, `.data` and `.__fnscope`. Helpers:
`fnscope.call(name, args)`, `await fnscope.describe(name)` (compact schema),
`await fnscope.list()` -> `[{name, mutating, summary}]` (plan mode filters mutating tools),
`await fnscope.index` (lazy alias for `list()`), `fnscope.log(value)` and routed `console.*`.
`return` is the script's own return.

**Bridge (in-process QuickJS):** the script sees only `__fnscope_call(name, argsJson)` and
`__fnscope_log(text)` as host globals; the call returns `{ok, data}` or
`{ok: false, error}` synchronously and the SDK turns it into a settled promise. There is no
stdio protocol, child process or module loader. The host returns bounded data, never a raw
observation.

**MCP:** when `tool_mode == "code"`, `mcp_bridge::list_tools` returns only `code.run` (the
same registry-driven spec) and `tools/call` rejects other names; the `fnscope mcp` stdio
front-end exposes only `code.run` when the server catalog is code-only. Legacy modes keep
the full list.
**CLI (optional):** `fnscope code --script FILE | --json - [--language javascript]` stays a
thin HTTP client: it posts one `code.run` through the existing `/agent/tools/call`
dispatcher and prints value + log; it embeds no JavaScript.
**Trace stages:** `code.start` (run, language, codeChars, mode, access), `code.call` (tool,
callId, ok, summary, durationMs), `code.finish` (run, calls, elapsedMs, ok, rescanned,
spillPath).

### Dependencies

- **rquickjs 0.15.0 + rquickjs-sys 0.15.0** (MIT) - embedded QuickJS-NG engine. `rquickjs`
  uses `default-features = false, features = ["std"]`; a direct `rquickjs-sys` pin keeps the
  engine at 0.15.0 or newer (RUSTSEC-2026-0709 is avoided at 0.15.0). The QuickJS C sources
  are compiled at build time, so every build lane needs a C compiler (`cc`).
- **Node.js 22+** (MIT) - no longer used by Code Mode; `runner/node.rs` still runs
  `workspace.invokeFn`.
- **Docker/Podman** (Apache-2.0) - optional existing `FNSCOPE_SANDBOX` lane for
  process-spawning runners; Code Mode spawns no process and does not need it.
- `opensrc` was run before the engine dependency was added; the decision is A-CM21 in
  `.reports/native-code-mode/decisions.md`.
### Architecture Notes

One module, one job:

```
crates/fnscope-server/src/agent/code_mode.rs   CodeTool, CodeRunHost, QuickJS worker,
                                                bridge globals, caps, code_run_spec
crates/fnscope-server/src/agent/code_manifest.rs signature index + return hints + 6KB budget
crates/fnscope-model/src/skills/fnscope-code.md built-in read-only Code Mode cookbook
crates/fnscope-server/src/agent/code_sdk.mjs   proxy SDK prelude (FnscopeError, list, index)
crates/fnscope-server/src/rescan.rs             rescan_code_batch: forced one GraphChanged
crates/fnscope-server/src/agent/catalog.rs     registry specs (nested shapes enriched)
crates/fnscope-server/src/agent/run/mod.rs     build_registry branch for code mode
crates/fnscope-server/src/agent/model.rs       code-mode prompt de-dup (<2,500 chars)
crates/fnscope-server/src/agent/guidance.rs    code-mode prompt section
crates/fnscope-server/src/ai_settings.rs       "code" in TOOL_MODES
crates/fnscope-server/src/agent/opencode.rs    ToolMode::Code + opencode-code session
crates/fnscope-server/src/agent/mcp_bridge.rs  one-tool code-mode tools/list
crates/fnscope-cli/src/code.rs                 `fnscope code` HTTP client
crates/fnscope-cli/src/cli.rs                  --language help (javascript only)
ui/src/ai/AiSettingsDialog.tsx                 Code segment + helper copy
ui/src/lib/toolMode.ts                        shared TOOL_MODES list
ui/src/assistant/                             expandable code row (not delivered yet)
```

Data flow:

```
model --code.run(code)--> CodeTool
   dedicated `fnscope-code` thread (8 MB native stack)
     QuickJS Runtime: 256 MB memory cap, 1 MB JS stack,
                      120 s interrupt clock + CancelToken
     wrapper + code_sdk.mjs prelude
       __fnscope_call(name, argsJson) --> CodeRunHost
           |- ServerPermission (plan / limited / ask; SSE-liveness fail-closed)
           |- ToolDispatcher --> ToolRegistry (exact catalog handler)
           |- UiBridgeTransport (live screen/UI)
           |- Tracer (code.start / code.call / code.finish)
           |- rescan_code_batch (exactly one GraphChanged)
           `- unique code-<run_id>-<seq> ids
   --> CodeRunResult (value + call log + bounded stdout) --> one model observation
```

Security: the script gets no project path, provider key, fnscope token or inherited
environment, and the embedded engine exposes no filesystem, child-process, network/socket,
module loader, `fetch`, `WebSocket`, `EventSource`, `process` or `Buffer` global (tested). The
256 MB memory cap and the interrupt handler bound a hostile loop; the project is reachable
only through `CodeRunHost`. The C toolchain needed to compile QuickJS is a build-lane
requirement, not a runtime surface.

Permissions: each bridge call runs in `CodeRunHost`, which asks the same `ServerPermission`
a direct call uses. Plan pre-denies mutating names before dispatch; limited access uses the
existing pending-reply map keyed by the nested call id, so
`POST .../permissions/{call_id}` works unchanged; with no attached SSE client the host fails
closed with `permission_unavailable`. The script clock pauses while a prompt is open and the
wait is capped at 600 s. Cancel fires the token, which the QuickJS interrupt handler observes
and aborts the script; finished `code.call` entries stay in the trace.

## Implementation Update (2026-12-23): Embedded QuickJS

The approved design ran model JavaScript as a Node child process over a stdio bridge. The
implementation was upgraded in place after review:

| Original design | Implemented upgrade |
|---|---|
| Node 22+ child with permission flags | QuickJS-NG embedded via `rquickjs 0.15.0` + `rquickjs-sys 0.15.0` (C compiler at build time) |
| stdio JSON-RPC (`@CALL`/`@RESP`/`@RESULT`) | in-process `__fnscope_call`/`__fnscope_log` bridge; SDK prelude in `code_sdk.mjs` |
| JS or TS (strip types) | JavaScript only; `typescript` rejected |
| wrapper guards as defense in depth | engine has no host globals; 256 MB memory cap, 1 MB stack, interrupt on 120 s/CancelToken |
| name-only manifest | registry-generated typed signature index + return hints (<=6 KB); cookbook in the built-in `fnscope-code` skill |
| `CodeSync` 0..1 rescan | `rescan_code_batch` forces exactly one `GraphChanged` per script |

Node remains required only for `workspace.invokeFn` (`runner/node.rs`). The QuickJS A/B v6 run
is complete: 17 steps, 16 `code.run`, 53 nested calls, 168,217 total tokens, 28,931 reasoning,
448,094 ms, 1 rescan, sealed final with a live test. The retained Code Mode v3 numbers are from
the prior Node runtime and stay labelled as such.
Decision records: A-CM21..A-CM24 in `.reports/native-code-mode/decisions.md`; limits in
D-68.

## Correction (2027-01-02): bounded REPL workers and snapshot cleanup

The persistent Code Mode REPL now matches the "bounded warm interpreter" intent:
`code_repl` keeps at most 4 warm QuickJS workers in a process-wide pool with a 10-minute
idle TTL and LRU eviction of the oldest idle worker (in-flight entries are evicted only
when no idle slot exists). `shutdown_all` drains the pool on server shutdown;
`evict_session` runs on assistant session reset/delete and watcher reset; `evict_project`
runs on project removal. REPL snapshots are capped at 512 KiB: the store rejects larger
writes, workers skip them with a `code.repl_snapshot` trace, and restore skips oversized
legacy rows. Session reset, session delete, and project forget remove every engine's
snapshot row for that session (builtin plus `engine:session` keys). Warm-session restore
semantics are unchanged. See `docs/decisions/0021-code-mode-repl-bounds.md` and drift
D-166.

## Non-Goals

- Making Code Mode the default before the A/B rerun passes.
- Replacing or altering `mcp`, `cli` or `both`.
- Giving the script project filesystem access or any credential.
- ~~Evaluating model JS inside the Rust process.~~ Superseded 2026-12-23: the embedded
  QuickJS runtime executes the model's JavaScript inside the server process, but the script
  holds no host authority.
- ~~Adding a container runtime or JS engine in this pack.~~ Superseded 2026-12-23: QuickJS is
  now the Code Mode runtime; no container runtime was added.
- Executing TypeScript in Code Mode (JavaScript only).
- Putting a JS engine in the CLI (it stays an HTTP client).
- Giving the script a module loader or any host global beyond the two bridge functions.
- Changing catalog semantics, schemas or handler behavior.
- Removing the capability directory for legacy modes.

## Out of Scope (Future)

- Delivered 2026-12-23: embedded QuickJS runtime via `rquickjs 0.15.0`; Node remains only for
  `workspace.invokeFn`.
- Persistent REPL state across turns; WASM isolation.
- TypeScript execution (the embedded runtime is JavaScript-only).
- Parallel or background `code.run` scripts.
- Per-call approval UI nested inside a code row.
- A code SDK for hosts other than fnscope.

## References

- GRILL-native-code-mode.txt - locked decisions
- docs/features/tool-mode-switch/ - the MCP/CLI/Both mode this extends
- docs/features/fnscope-agent/ - the ReAct loop and unified tool contract
- docs/contract/rust-api.md - tool registry and assistant contract (§55 Code Mode)
- crates/fnscope-server/src/agent/{code_mode.rs,code_manifest.rs,code_sdk.mjs}
- crates/fnscope-server/src/agent/{catalog.rs,mcp_bridge.rs,model.rs,guidance.rs,run/mod.rs}
- crates/fnscope-server/src/{rescan.rs,runner/node.rs}
- crates/fnscope-cli/src/{code.rs,cli.rs}
- .reports/native-code-mode/{decisions.md,verification.md}
- docs/drift.md - project-wide drift (D-67, D-68)
