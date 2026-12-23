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

## A-CM15 - Node's permission model is the runtime boundary (as implemented)

- **Decision:** run the model script with Node's permission flag (`--permission` on Node >= 24,
  `--experimental-permission` below), a scratch-only readable/writable root, a clean
  environment and no project path. Retry the other flag spelling only when Node rejected the
  flag before any script ran.
- **WHY:** Node 22+ is already a hard runner requirement, and this gives a real filesystem
  boundary without a new dependency. The script holds no authority; every effect returns to
  `CodeRunHost`.
- **Rejected:** evaluating model JS in the Rust process; requiring Docker for everyone;
  adding Deno/Bun or an embedded engine in this pack.
- **Source:** `crates/fnscope-server/src/agent/code_mode.rs` (`permission_flag`,
  `run_script`, `ScratchDir`, `resolve_code_node`); GRILL A-CM6; implemented 2026-12-23.

## A-CM16 - Host-lane network residual accepted; TypeScript requires Node 22+

- **Decision:** document that Node's permission model covers the filesystem and child
  processes, not sockets. The host lane gets no network isolation; the optional container
  lane adds `--network=none`, and the script never receives a credential. TypeScript is
  stripped, never type-checked: Node 22 uses `--experimental-strip-types`, Node 23+ strips
  natively, and older Node is rejected.
- **WHY:** honest limits beat a false sandbox claim; TypeScript support must not silently
  depend on the host's Node major.
- **Rejected:** claiming full network isolation on the host lane; requiring a new JS engine
  for this pack.
- **Source:** `code_mode.rs:9-15`, `:54-55`, `:322-335`; PRD-TRD Architecture Notes.

## A-CM17 - Keep Code Mode opt-in after the A/B run

- **Decision:** `toolMode` stays `mcp` by default. Code Mode remains experimental.
- **WHY:** total tokens fell 79.0% and completion/accuracy held, but 13 steps missed the 3-6
  target, reasoning rose 208.1% and wall time rose 65.9%. The evidence does not justify a
  default change.
- **Rejected:** making code the default now; discarding the mode because the step target
  missed.
- **Source:** `.reports/native-code-mode/verification.md`; PRD-TRD Non-Goals.

## A-CM18 - Record the doc-vs-code gaps in D-67 instead of silently amending claims

- **Decision:** log the permission-outcome mismatch, the stdio MCP legacy merge, the
  policy-less MCP JSON-RPC route, the host-lane network residual and the codegen stub
  fallback in `docs/drift.md` under one open entry owned by native-code-mode.
- **WHY:** drift is a gate. The PRD promised `permission_unavailable` and one MCP tool, and
  the implementation does not literally deliver either in every host.
- **Rejected:** editing old drift rows; declaring the pack clean.
- **Source:** `docs/drift.md` D-67; drift lines in `simulate.sh`.

## A-CM19 - The post-implementation sim is canonical; the design sim is archived

- **Decision:** `docs/features/native-code-mode/simulate.sh` is the current simulation and
  prints `SIM_OK`; the pre-implementation design sim moved to
  `docs/features/native-code-mode/archive/simulate-pre.sh` for history only.
- **WHY:** one current script must own the contract; keeping two live sims invites drift.
  The design sim stays in the archive because it records the locked intent.
- **Rejected:** deleting the design sim; keeping both at the top level.
- **Source:** feature-pipeline Phase 6; `IMPL-native-code-mode.md` Test Strategy.

## A-CM20 - Critic remediation: local P1 fixes plus explicit residuals

- **Decision:** after the independent critic review (8 P1, 13 P2), fix the local defects:
  V8 heap cap, wrapper prelude neutralizing `process.kill/exit/binding/dlopen` and network
  globals (defense in depth), Unix process-group / Windows tree kill, startup-only
  permission-flag retry, TypeScript strip-types flag only below Node 23.6, failure-only
  `rescanned`, tail-plus-failures call log, `callId`/`spillPath` trace fields, one final
  coordinator rescan per successful filesystem mutation, one-tool stdio MCP in Code Mode,
  and fail-closed `permission_unavailable` when no UI SSE stream is attached. Keep the
  Node host lane explicitly non-sandboxed and the MCP JSON-RPC policy gap as accepted
  residuals.
- **WHY:** each local fix costs little and closes a concrete gap between the locked pack
  and code; a fake isolation claim or a long unanswerable prompt wait is worse than an
  honest documented limit.
- **Rejected:** claiming network/process isolation from Node permissions alone; blocking
  the PR on a new container sandbox; letting limited-access prompts hang 600 s with no UI.
- **Source:** `.reports/native-code-mode/critic-review.md`, `docs/drift.md` D-67 note,
  `crates/fnscope-server/src/agent/{code_mode.rs,stream.rs}`, `crates/fnscope-server/src/lib.rs`,
  `crates/fnscope-cli/src/mcp.rs`; implemented 2026-12-23.

## A-CM21 - Embedded QuickJS replaces the Node child process for Code Mode

- **Decision:** run model scripts in QuickJS-NG embedded through `rquickjs = 0.15.0`
  (`default-features = false`, `features = ["std"]`) plus a direct `rquickjs-sys = 0.15.0`
  pin. The engine runs on a dedicated `fnscope-code` thread with a 256 MB memory cap, a
  1 MB JS stack and an interrupt handler for the 120 s clock and `CancelToken`. Only
  `__fnscope_call` and `__fnscope_log` are host globals.
- **WHY:** it removes the child process, the stdio bridge and the host filesystem/network
  surface the script could reach, gives hard memory/stack/time bounds, and drops Node as a
  Code Mode runtime requirement. `workspace.invokeFn` still uses `runner/node.rs`.
- **Rejected:** keeping the Node permission-flag runner with wrapper guards; relying on the
  optional container for isolation; Boa (pure Rust but a heavier embed for this use);
  evaluating model JS in the host context without an engine boundary.
- **Source:** `crates/fnscope-server/Cargo.toml`,
  `crates/fnscope-server/src/agent/code_mode.rs`, A-CM15/A-CM16 (superseded),
  `docs/contract/rust-api.md` §55.

## A-CM22 - Registry-generated signature index plus one recipe, under 6 KB

- **Decision:** `code_manifest::code_run_description(registry, mode)` renders a short intro,
  cross-tool rules, one canonical chaining recipe and a typed signature index generated
  from `ToolRegistry::specs()` for executable tools. `MAX_DEPTH = 2`, `MAX_PROPS = 12`,
  arrays do not consume depth, `[mut]`/`[ui]` markers, plan intro blocks `[mut]`. Each
  signature also gets a compact return hint from `return_hint(name)` (`->{...}` shapes, and
  `dryRun defaults true; false writes` for `workspace.generateCode`), manually curated
  beside the renderer because `ToolSpec` has no output schema; the header legend is
  `str=string bool=boolean num=number obj=object`.
- **WHY:** the model must not guess argument shapes, and a hand-written list would drift on
  the first schema change. Measured on the 62-tool test registry: index 4,925 chars,
  description 5,972 build / 5,977 plan against the 6,000-char budget test (28/23 chars of
  headroom). The live v6 server rendered 5,739 chars (4,692-char index, 1,047 chars of
  preamble/rules/recipe).
- **Rejected:** the name-only manifest from the design; sending every full JSON Schema
  (multi-kilobyte each); a hand-maintained cheat sheet; omitting nested shapes entirely.
- **Source:** `crates/fnscope-server/src/agent/code_manifest.rs`,
  `crates/fnscope-server/src/agent/catalog.rs` (SchemaRelation-shaped relations),
  `docs/contract/rust-api.md` §55.
- **Superseded (counts and recipe only, 2026-12-23):** A-CM25 moved the recipe into the
  built-in `fnscope-code` skill and added the `workspace.read_file` hint; current counts are
  fixture 4,949 / 5,659 / 5,664 and derived live 5,426 / 5,431.

## A-CM23 - JavaScript only; the CLI stays a thin HTTP client

- **Decision:** `code.run`'s `language` enum is `["javascript"]` with an optional default;
  `parse_code_args` and `fnscope code` reject `typescript`; `fnscope code` posts one
  `code.run` to the server dispatcher and embeds no JavaScript.
- **WHY:** QuickJS executes JavaScript; shipping TypeScript would need a transpiler and
  would hide type errors. A second embedded runtime in the CLI would duplicate the authority
  and the sandbox for no gain.
- **Rejected:** stripping TypeScript in the native runtime; embedding QuickJS in the CLI;
  silently ignoring the language field.
- **Source:** `code_mode.rs::parse_code_args`, `crates/fnscope-cli/src/{code.rs,cli.rs}`,
  test `typescript_is_rejected_because_code_mode_runs_javascript_only`.

## A-CM24 - Force exactly one GraphChanged per Code Mode batch

- **Decision:** add `RescanCoordinator::rescan_code_batch(scope, source)`, which shares the
  pipeline with `rescan` but passes `announce = true`; Code Mode calls it once after any
  successful filesystem-mutating call. Legacy `rescan` keeps the silent no-op.
- **WHY:** nested tools (for example `workspace.write_file`) already rescan internally, so
  the final coordinator pass saw `unchanged: true` and published nothing. Subscribers still
  need exactly one `GraphChanged` for the script batch; two writes must not publish two or
  zero events.
- **Rejected:** per-call rescan; publishing nothing on a no-op; changing the legacy
  `rescan` semantics for every caller (watcher, tests).
- **Source:** `crates/fnscope-server/src/rescan.rs`,
  `crates/fnscope-server/src/agent/code_mode.rs` (`requires_final_rescan`,
  `two_file_writes_trigger_exactly_one_coordinator_rescan`).

## A-CM25 - Move the Code Mode cookbook into a read-only `fnscope-code` skill

- **Decision:** add `CODE_SKILL_ID = "fnscope-code"` to the built-in skills
  (`crates/fnscope-model/src/skills/fnscope-code.md`, 4,463 chars, `builtin: true`), surfaced
  by `skill.list` only in code mode and served by `skill.get` like the other built-ins.
  `builtin_skill_in_mode` now treats `code` as a real mode (`fnscope-cli` in `cli|both`,
  `fnscope-mcp` in `mcp|both`, `fnscope-code` only in `code`), and `GoalTool::with_tool_mode`
  keeps `"code"` instead of normalizing it to `mcp`. The canonical recipe moved out of
  `code.run` into the skill, `CALL_RULES` gained a terse pointer to it, and
  `workspace.read_file` gained the `->{path,text,truncated}` return hint. `skill.get` now
  returns `{skill, truncated}`.
- **WHY:** the v6 A/B showed repeated read_file return-shape failures and a 16-script run;
  a single opt-in cookbook can carry the limits, exact shapes, gotchas and recipe without
  bloating every prompt. Moving the recipe out keeps the description at 5,659/5,664 chars
  (341/336 headroom) instead of 23 chars, so the read_file hint fits. The pointer is
  selective (multi-step work only), so a trivial read costs nothing.
- **Rejected:** inlining all gotchas in `code.run` (budget) or in `guidance.rs` (repeats
  every turn); forcing the skill load on every turn; leaving `fnscope-code` visible in MCP
  or CLI mode (it teaches the Code SDK only).
- **Source:** `crates/fnscope-model/src/{lib.rs,skills/fnscope-code.md}`,
  `crates/fnscope-server/src/agent/{code_manifest.rs,guidance.rs,tools/goal.rs}`,
  `docs/contract/rust-api.md` §46/§55, A-CM22 (recipe part superseded).
