# Goal ledger — modular ReAct agentic harness (P0–P5)

Instruction: `goal-stack-delivery` with `fnscope_modular_react_agentic_harness_specification_p0_p5.md`.
Route: feature-pipeline for each stacked layer; P0 is the schema/projection pack.
Goal skill: no repo-local `goal` skill; used `execute-pack` with the supplied spec as the pack
source, per goal-stack-delivery §1.

## Goal Contract

- **Outcome:** a server-owned ReAct loop inside `#sN` scopes, with typed tools, suspended
  permissions, real file/codegen/invoke/diagnostics, and sub-agent/MCP boundaries.
- **Evidence:** every layer runs `cargo fmt --all -- --check`, `cargo test --workspace`,
  `npm --prefix ui test`, `node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
  `bash scripts/check-culture.sh`; P0 additionally proves historical `actions_json` projection.
- **Scope in:** `crates/fnscope-store`, `crates/fnscope-server/src/agent`, `ui/src/assistant`,
  contract/decision docs, the new `crates/fnscope-agent` crate from P1.
- **Scope out:** merging the stack, release/publish, version bump, any change to the locked
  hidden-context or 50K memory rules.
- **Authority:** implementation decisions delegated; merge/publish remains a human gate.
- **Budget:** one attempt per layer; a red full gate stops the stack and is reported.

## Stack

| Layer | Branch | Base | Status |
|---|---|---|---|
| P0 | `feat/agent-p0` | `main` | implementing |
| P1 | `feat/agent-p1` | `feat/agent-p0` | queued |
| P2 | `feat/agent-p2` | `feat/agent-p1` | queued |
| P3 | `feat/agent-p3` | `feat/agent-p2` | queued |
| P4 | `feat/agent-p4` | `feat/agent-p3` | queued |
| P5 | `feat/agent-p5` | `feat/agent-p4` | queued |

## Decisions

- See `docs/features/fnscope-agent/GRILL-fnscope-agent.txt` and
  `docs/decisions/0001-agent-react-harness.md`.
- Server-owned execution, durable `s<assistantSeq>`, Rust JSON Schema, command diagnostics,
  doom-loop 3/4, MCP → ExternalHarness → ACP.

## Iterations

### P0 — attempt 1

- Added schema 9 tables, CRUD, per-scope event route, historical projection, UI event rows.
- Next: scoped store/server tests, UI tests, full gate, commit, PR.

### P0 � gate

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` 588 passed, 0 failed.
- `npm --prefix ui test` 121 passed.
- `node ui/scripts/check-ui.mjs` UI_CHECK_OK (141 source files).
- `bash ui/build.sh` rebuilt dist.
- `bash scripts/check-culture.sh` CULTURE_OK.
- Commit and PR next; stack merge remains a human gate.

### P1 � attempt 1

- Added `crates/fnscope-agent` (events, registry, bounded controller) with 8 tests.
- Added server adapters: fenced model, store sink, SSE stream, `workspace.read_file`,
  `workspace.list_dir`; `agentLoop: true` branch, deferred actions, max_tokens 4096.
- Server tests: 12 agent/route tests; focused route test proves a full HTTP loop.
- UI: SSE subscription with buffered events, event rows plus chip fallback, post-ask event fetch.
- Next: full gate count, culture, commit, PR.

### P2 � attempt 1

- Added native `answer_with_tools`, JSON Schema catalog for the full action surface, and
  `validate_arguments` at the controller boundary.
- Invalid arguments now produce `ActionFailed` + a `role: tool` transcript entry; the model gets a
  repair step. Deferred UI actions are archived only after validation.
- Native test: a backend returns `blueprint.upsertSchema`, `blueprint.upsertDraft` and
  `workspace.generateCode` as tool calls (no fence); all three validate and archive, zero
  `ActionFailed`.
- Gates: fmt OK, **607 Rust tests**, 121 UI tests, UI_CHECK_OK (141), UI build, CULTURE_OK.
- PR #32; stack #31 now contains #29 ? #30 ? #32.

### P3�P5

- Queued, not started. P3 needs the suspended permission gate and UI reply surface; P4 needs
  server-side mutation/codegen/rescan/diagnostics; P5 needs delegation and MCP. No red branch was
  stacked.

### P3 � suspended permissions, attempt 1

- Ordered allow/ask/deny rules (last-match-wins, deny > ask > allow); `plan` denies mutations and
  advertises read-only tools; `build` asks before terminal/destructive actions.
- `PermissionAsked` suspends the tool on a reply channel; the endpoint resolves `once`/`always`/
  `reject` + feedback, and a 600-second wait rejects instead of silently allowing.
- UI: Plan/Build toggle and Allow once / Always / Reject on pending rows.
- Gates: fmt OK, **615 Rust tests**, 121 UI tests, UI_CHECK_OK (141), UI build, CULTURE_OK.
- PR #33; stack #31 now contains #29 -> #30 -> #32 -> #33.

### P4 � real edits, code bodies, live invoke, diagnostics

- `DraftFnStep.code/language` persisted in schema 10; codegen emits authored bodies per stack and
  keeps a visible stub only when no step has code.
- Server-owned `write_file`, `patch_file`, `scanProject`, `generateCode`; writes and patches rescan.
  `/api/workspace/refresh` re-parses every root. `invokeFn` detects an installed runtime, returns the
  real output with `simulated:false`, and labels (or refuses) otherwise.
- Post-mutation `Diagnostics` command per stack, emitted as one event and fed back to the model.
  `AssistantResponse.wrote` reloads the UI graph.
- Tests: codegen body, generated code on disk, real Python `greet("Ada")` = `Hello, Ada!`, diagnostics
  extraction. Gates: fmt OK, **623 Rust tests**, 122 UI tests, UI_CHECK_OK (141), build, CULTURE_OK.
- PR #34; stack #31 now six-layer ready up to P4.

### P5 � delegation and MCP, attempt 1

- `task` opens `s<parent>.<k>` with parent link, isolated history and plan/build policy; children get
  no `task`. Parent observation carries `childScopeId`; UI fetches and renders a collapsible sub-scope.
- `ExternalHarness` trait + `TaskTool`; local child runner is one implementation.
- MCP `McpClient`/`register_mcp_tools` under the same policy; `StdioMcpClient` speaks JSON-RPC over
  stdio, with `FNSCOPE_MCP_SERVERS` config. Fake-server test proves `fake_echo` lists, registers and
  returns `echo:hi`.
- Gates: fmt OK, **629 Rust tests**, 122 UI tests, UI_CHECK_OK (141), UI build, CULTURE_OK.
- PR #35; stack #31 contains #29 -> #30 -> #32 -> #33 -> #34 -> #35. Human merge gate only; nothing
  merged, published or tagged.
