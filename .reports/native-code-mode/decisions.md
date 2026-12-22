# Native Code Mode - decision register

Register of the locked architecture decisions. IDs match
`docs/features/native-code-mode/GRILL-native-code-mode.txt`. Every entry is Locked unless
marked otherwise. Format: WHY / rejected alternative / source.

## A-CM1 - `code` is a fourth Tool Mode, default stays `mcp`

- **WHY:** the experiment must be reversible and legacy sessions must be untouched until the A/B run proves it.
- **Rejected:** making code the default on merge.
- **Source:** tool-mode-switch GRILL; `ai_settings.rs` `TOOL_MODES`.

## A-CM2 - Code Mode advertises exactly one tool, `code.run`

- **WHY:** the 59-schema menu is the per-step prompt cost and the one-call-per-step driver.
- **Rejected:** keeping all 59 tools with shorter descriptions.
- **Source:** approved architecture summary; baseline measurement (A-CM13).

## A-CM3 - SDK mirrors registry names; manifest generated; `describe` on demand

- **WHY:** one source of truth, no drift, progressive schema disclosure.
- **Rejected:** hand-written friendly facade; preloading every schema into the runner.
- **Source:** `catalog.rs::tools()`; `ToolRegistry`.

## A-CM4 - every call goes through host-side `ScopeToolRuntime`

- **WHY:** nested calls must obey the same authority as direct calls; the script holds none.
- **Rejected:** script calls `/agent/tools/call` directly with a token.
- **Source:** `tool.rs::ToolDispatcher`; `permission.rs::ServerPermission`.

## A-CM5 - stdio JSON-RPC bridge, never script-to-HTTP

- **WHY:** no network or token inside the sandbox; permissions, cancel and events stay host-side.
- **Rejected:** loopback HTTP from the script; one bespoke CLI call per tool.
- **Source:** approved architecture; `sandbox.rs` `--network=none`.

## A-CM6 - Node 22+/24 with permission flags; optional container; future embedded engine

- **WHY:** Node already ships; permission flags give a real FS boundary; containers add network isolation where installed.
- **Rejected:** in-process eval; Docker required for everyone; Deno/Bun.
- **Source:** `runner/node.rs` Node 22 preflight; `runner/sandbox.rs`.

## A-CM7 - plan denies mutations; limited asks or fails closed; cancel kills the tree

- **WHY:** code mode must not become a permission bypass.
- **Rejected:** one approval for the whole script.
- **Source:** `permission.rs`; `catalog.rs::tools_for_mode("plan")`.

## A-CM8 - at most one rescan per mutating batch; none for DB-only

- **WHY:** 47 calls must not pay 47 rescans; the graph only needs the final state.
- **Rejected:** per-call rescan; never rescan.
- **Source:** `rescan.rs::RescanCoordinator`; `run/mod.rs` post-turn rescan.

## A-CM9 - model history gets value + call log only

- **WHY:** keeping nested JSON out of context is the point of code mode.
- **Rejected:** appending every nested observation; returning bare `ok`.
- **Source:** `ToolObservation` spill in `tool.rs`.

## A-CM10 - time, call, memory and output caps; spill oversized output

- **WHY:** model-generated loops must not hang or OOM the server.
- **Rejected:** relying on the outer turn step limit alone.
- **Source:** runner `RunLimits`; sandbox memory caps.

## A-CM11 - trace `code.start` / `code.call` / `code.finish`; one expandable UI row

- **WHY:** one action-sized row for the operator, full audit trail underneath.
- **Rejected:** 47 separate rows; hiding nested calls.
- **Source:** `trace.rs` stages; assistant event rows.

## A-CM12 - OpenCode gets a one-tool MCP endpoint; CLI optional; legacy unchanged

- **WHY:** one runtime for every host; no regression while measuring.
- **Rejected:** per-host code protocols; changing the endpoint for all modes.
- **Source:** `mcp_bridge.rs::list_tools`; `opencode_config_value`.

## A-CM13 - fixed hotel prompt/model/thinking; recorded baselines; 3-6 step target

- **WHY:** only a fixed comparison is honest.
- **Rejected:** cross-model or cross-thinking comparisons; "feels faster".
- **Source:** orchestrator measurement: MCP 18 steps/47 calls/685,697 tokens/10,190 reasoning/310.6s; old MCP 20/771,737; CLI 35/1.235M.

## A-CM14 - share and harden `ScopeToolRuntime`; fix AllowAll at least on the code path

- **WHY:** code mode must not inherit a bypass the direct routes have.
- **Rejected:** a parallel code-only policy.
- **Source:** `mcp_bridge.rs` `let mut gate = AllowAll`; `lib.rs` dispatcher route.
