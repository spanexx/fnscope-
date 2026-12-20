# VERIFY - tool mode switch

Pack: `tool-mode-switch`
Branch: `feature/tool-mode-switch`
Date: 2026-12-20
Contract: `docs/contract/rust-api.md` §55

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | `FMT_EXIT:0` |
| `cargo test --workspace` | `TESTS_EXIT:0` (second clean run; one earlier run hit a transient node timeout) |
| `npm --prefix ui test` | 189 passed |
| `npm --prefix ui run check` | `UI_CHECK_OK (180 source files)` |
| `bash ui/build.sh` | dist rebuilt (`app.js` 1,501,727 bytes) |
| `node docs/features/tool-mode-switch/simulate.mjs` | `SIM_OK` |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK` (UI stamp `935b137c931c5a30`) |

All four surfaces were rebuilt, reinstalled and re-checked at the same UI stamp:
browser server, WSL CLI, Windows CLI and the Tauri desktop app.

## Live A/B

Same fixture (`tests/fixtures/sample_app`), same seeded goal, same prompt, same model
(`fnscope/deepseek-v4.1-flash`) and thinking level, one fresh arm per tool mode, run over the
live HTTP API of the installed server. Each arm used its own temp `HOME`, database and OpenCode
session, and the mode was switched through `PUT /api/ai/settings` before the turn.

### Task result

Both arms completed the whole task: User and Wallet schemas (required string fields), a
`belongsTo` relation from `Wallet.ownerId` to User, a `loadWallet` draft with one typed
`walletId` input and a concrete lookup step, a `reads` edge to Wallet, and a saved ordered plan
whose patches reference the real schema and draft ids.

- MCP arm: 2 plan patches (`patch_1_wallet_schemas`, `patch_2_load_wallet_draft`).
- CLI arm: 1 plan patch (`patch-wallet-foundation`) referencing both schema ids and the draft id.

### Token table

| Metric | MCP arm | CLI arm |
| --- | --- | --- |
| Steps (assistant messages) | 8 | 16 |
| Tool calls (all) | 14 | 20 |
| fnscope MCP calls | 12 | 0 |
| Shell calls | 0 | 18 |
| Uncached input tokens | 19,535 | 20,056 |
| Cache-read tokens | 131,072 | 269,952 |
| Output tokens | 1,500 | 2,268 |
| Reasoning tokens | 211 | 881 |
| Total tokens | 152,318 | 293,157 |
| Tool output chars | 10,620 | 37,781 |
| Wall time | 205.0 s | 160.2 s |

Reading: removing the MCP schemas did not lower total tokens in this run. Uncached input is
almost identical, but the CLI arm took twice as many steps and produced 3.5x the tool output
(help text and JSON through bash), so it paid more cache reads, output and reasoning. It was
faster in wall time. This is one run per arm, not a benchmark.

### Rendered prompt and schema size

| Piece | MCP arm | CLI arm |
| --- | --- | --- |
| System prompt | 7,102 chars | 8,301 chars |
| Tool schemas sent | 59 tools, 20,310 chars compact JSON | 0 |
| User prompt text | 2,624 chars | 2,655 chars |
| Total before the model | ~30,036 chars | ~10,956 chars |

The MCP schema payload is 4,216 chars of descriptions plus 12,534 chars of input schemas. The
CLI guidance is 1,199 chars longer than the MCP guidance because it teaches discovery, scoping
and shell safety, but the CLI arm sends no `fnscope_*` schema at all; the same catalog is
available on demand through `fnscope tool list --json`.

### CLI prompt and session checks

- Sidecar config has no `mcp` key (keys: `$schema`, `model`, `permission`, `provider`).
- Trace `mcp.call` count is 0; the session was created with engine id `opencode-cli`.
- The rendered system prompt contains no `fnscope_*` name, no `tools.discover` and no
  "fnscope MCP server"; MCP appears only as "MCP tooling is intentionally disabled" and
  "never guess MCP names".
- The assistant used `fnscope --help`, `fnscope goal list --json`, `fnscope schema list`,
  `fnscope draft list`, `fnscope plan list`, `fnscope tool list --json`, `fnscope tool call`,
  and `fnscope <group> --help` through bash, and read `.agents/goals/GOAL.md`.
- Both arms show 2 `messages.reconcile_failed` trace rows: throttled polling reconciliation
  failed while SSE stayed alive, and the SSE stream plus the idle reconciliation finished the
  turn. Trace noise, not a turn failure.

### CLI bridge check (same running CLI-arm server)

| Check | Result |
| --- | --- |
| `fnscope tool list` | 59 tools grouped by namespace |
| `fnscope tool list --json` | 59 tools, 0 names prefixed `fnscope_`, every tool has `inputSchema` |
| `fnscope tool call goal.list --json '{}'` | 1 goal, active goal id and skill |
| `fnscope tool call plan.list --file ...` | 1 plan with its patches |
| plan-mode mutating call | HTTP 403 `tool blueprint.upsertSchema mutates the project and plan mode is read-only` |
| build-mode mutating call | `saved schema BridgeProbe` with `schemaId`, then `schema list` shows it |
| rescan after dispatcher mutation | rescan ran; no graph change line because a blueprint schema is not a source function |

## CLI parity gaps and handling

- The CLI has no MCP JSON schemas. It discovers through `fnscope --help`, `fnscope <group> --help`
  and `fnscope tool list [--json]`, and the guidance requires discovery before guessing.
- `fnscope tool call <name>` reaches every backend tool through the same REST dispatcher the
  MCP bridge uses (`GET .../agent/tools`, `POST .../agent/tools/call`), so names and
  observations cannot drift. Arguments come from inline JSON, `--file <path>` or `--json -`.
- UI-only tools (`ui.*`, `app.*`, terminal send/read, focus, task, todo, flow) are not
  reimplemented. The CLI prompt states they are unavailable and tells the assistant to say so.
- `goal.import` exists only in the CLI (it is not an MCP tool); that is a CLI superset, not a gap.

## Hard-enforced vs prompt-only boundaries

Hard-enforced:

- REST dispatcher rejects an unknown access level with HTTP 400 and a mutating call in plan
  mode with HTTP 403 (`crates/fnscope-server/src/lib.rs`, `scoped_agent_tool_call`).
- OpenCode permission asks are routed through `ServerPermission`: plan mode denies mutating
  actions, limited access asks for shell/edit/generateCode and destructive blueprint deletes,
  full access allows the standard surface while keeping explicit denies (`rm -rf`, `sudo`).
- CLI mode removes `mcp.fnscope` from the sidecar config, so zero fnscope MCP schemas exist.
- Session isolation is per engine id (`opencode`, `opencode-cli`, `opencode-both`).

Prompt-only (locked in the GRILL):

- Limited access for fnscope tool calls through the CLI dispatcher stays prompt plus
  OpenCode's ask permission; the stateless REST route cannot raise an interactive approval.
- Goal ownership (propose-only), completeness/page reading, dry-run authority and milestone
  cadence are behavioral rules in the shared guidance.

## Notes

- The first live MCP attempt ran against a single-scope `fnscope open <path>` server. A
  completed mutating tool triggers a rescan that rebuilds the scope registry, renaming the scope
  from `default` to `project-<hash>`; the sidecar stayed bound to `default` and later calls
  failed with `unknown scope: default`. The A/B was rerun in stored-workspace mode, where the
  scope id is the root hash from the start. This interaction is pre-existing and not caused by
  the tool-mode feature.
- Evidence lives outside the repo in the Downloads folder under
  `toolmode-ab-evidence/arm-{mcp,cli}/` plus `toolmode-ab-evidence/browser/`
  (`capture.json`, `sizes.json`, `opencode-db.json`, `fnscope-db.json`, trace logs, configs,
  system prompts, CLI bridge output and the settings screenshot).
