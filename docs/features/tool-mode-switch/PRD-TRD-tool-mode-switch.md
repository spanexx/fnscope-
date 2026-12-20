# PRD-TRD - tool mode switch (MCP | CLI | Both)

Pack: `tool-mode-switch`
Route: feature-pipeline
GRILL: `docs/features/tool-mode-switch/GRILL-tool-mode-switch.txt`
Contract: `docs/contract/rust-api.md` §55

## Outcome

A user-facing Tool mode switch in AI Settings that changes only the tool interface the
assistant sees. MCP (default) keeps today's behavior; CLI removes the fnscope MCP server
from the sidecar config (zero `fnscope_*` schemas) and teaches the fnscope CLI; Both keeps
MCP and adds the CLI. Sessions are isolated per mode and every run is labeled.

## 1. Settings and API

`SavedAiSettings` / `AiSettings` / `AiSettingsView` / `AiSettingsUpdate` gain `tool_mode`
(`toolMode`, default `"mcp"`, one of `mcp|cli|both`). `validate_update` rejects anything
else. `save` preserves the saved value when the update omits it.

`OpencodeSettings::from_env` reads `FNSCOPE_OPENCODE_TOOL_MODE` (startup-only, same pattern
as `FNSCOPE_OPENCODE_MODEL`); the effective value is the env override when valid, else the
saved value. The view adds `toolModeEnvOverride: bool` so the UI can say the env var wins.
`get`/`put`/`delete` round-trip through `reload_ai`; the lazy config-diff respawn in
`ensure_sidecar` replaces the sidecar when the mode changes the config.

The view also adds `cliAvailable: bool`, `cliBinary: String` and `cliReason` (optional)
from the resolved fnscope executable, so the UI can fail visibly.

## 2. Sidecar wiring (`opencode.rs`)

- `opencode_config_value(..., tool_mode)`: `mcp.fnscope` is emitted only for `mcp` and
  `both`; `cli` omits the whole `mcp` key.
- `OpencodeTurnInput.tool_mode` carries the effective mode for the turn.
- `spawn_sidecar` sets, for `cli` and `both`: the resolved fnscope binary directory
  prepended to `PATH`, `FNSCOPE_DB` (the active store path), `FNSCOPE_SCOPE`
  (project scope id), `FNSCOPE_SERVER_URL` (the loopback base URL), `FNSCOPE_TOOL_MODE`,
  `FNSCOPE_TURN_MODE` (plan/build) and `FNSCOPE_ACCESS` (full/limited). `mcp` mode keeps
  today's env exactly.
- `fnscope_binary()` resolution: sibling of the current executable on Windows
  (`fnscope.exe` next to `fnscope-desktop.exe` / current exe), sibling `fnscope` on
  POSIX, then `PATH`. Missing -> `cliAvailable=false` with a reason; a CLI turn without
  the binary fails with a clear message instead of starting.
- Session key: `opencode_engine_id(mode)` = `opencode` (mcp), `opencode-cli` (cli),
  `opencode-both` (both); `ensure_session` takes that id.
- `turn.start` trace records `toolMode` and the CLI binary when relevant.

## 3. Guidance (`guidance.rs`)

```rust
/// Builds the complete system guidance for one turn mode and tool interface.
pub fn native_guidance_for(mode: &str, subagents: bool, tool_mode: ToolMode) -> String;
```

`native_guidance_with(mode, subagents)` = `native_guidance_for(..., ToolMode::Mcp)`.
`runtime_rules(tool_mode)` = shared rules + tool interface.

Shared rules (identical in every mode, tool-names kept generic): fnscope is the source of
truth; never invent ids/paths/fields; draft upserts require name and kind and real code in
step bodies; prefer one dry-run then one real codegen and read generated files; invoke
tests with the workspace invoke tool or a real command; respect permission policy; the
active goal is user-owned at `.agents/goals/GOAL.md` - never edit it, propose only; skills
live in `.agents/skills/<name>/SKILL.md`; plans reference real ids; screen tools serve
screen requests; grouped progress updates, not per-call narration; finish with a concise
plain-English answer.

MCP tool interface: today's text (tools.discover, `fnscope_*` names, ui.*/app.*).

CLI tool interface (tight, no schemas):

- Mode header: CLI tool mode active; the fnscope MCP server is intentionally disabled in
  this session - do not call or search for `fnscope_*` MCP tools; use the shell tool to run
  the `fnscope` CLI for goals, skills, plans, blueprints, schemas, drafts, edges, graph
  inspection and rescans. State the active mode and access level.
- Scoping: `fnscope` is on PATH and pre-bound through `FNSCOPE_DB`, `FNSCOPE_SCOPE` and
  `FNSCOPE_SERVER_URL`; never hunt for SQLite files or other projects. `fnscope --help`
  confirms orientation.
- Discover before calling: never guess subcommands, flags or JSON fields; run
  `fnscope --help` or `fnscope <group> --help` first. One-line group index: `goal`,
  `skill`, `plan`, `schema`, `draft`, `type`, `annotation`, `change`, `scan`, `check`,
  `generate`, `tool`, `open`, `projects`, `create`, `env`.
- Structured input and shell safety: prefer `--json` output when parsing; on Windows and
  POSIX pass multi-line or nested JSON by file or stdin (`@FILE` / `-`, or
  `fnscope tool call <name> --file <path>` / `--json -`) instead of nested quotes; clean
  up temp payload files; bound output with paging/filtering; check exit code and stderr.
- Workflow playbook: goal before planning; on `truncated: true` or an outline/incomplete
  warning read the remaining pages before planning; skills before specialized work;
  real ids from outputs and fix hinted ids directly; draft language is authoritative for
  codegen and a dry-run stays authoritative unless the blueprint changed; change
  blueprint previews stay separate; batch independent reads; after editing source files
  rescan so the graph and UI stay in sync.
- UI tools: live screen/UI navigation is unavailable in CLI-only mode; do not invent UI
  tool calls - tell the user when a view switch would help.
- Error recovery: read the error and the subcommand help once, fix the call; never retry
  an identical failing command or guess MCP names.
- Milestones: one or two sentences after a coherent milestone; be transparent about
  failures and partial reads.

Both: shared rules + a short combined section: MCP tools and the CLI are both available;
pick one transport per task and do not duplicate the same operation.

`compose_prompt(context, question, mode, tool_mode)` uses the matching one-paragraph
transport blurb. Spill/validation hints produced for CLI turns point at shell/file paging
and `fnscope` commands, never unavailable MCP tools.

## 4. CLI (`crates/fnscope-cli`)

- Env defaults: `FNSCOPE_DB` for `--db`, `FNSCOPE_SCOPE` for the workspace scope, resolved
  once in `main`.
- `fnscope tool list [--scope ID] [--db FILE] [--server URL]` -> GET
  `/api/scopes/{id}/agent/tools`, compact names grouped by namespace.
- `fnscope tool call <name> [--json JSON | --file FILE | --json -] [--scope ID]
  [--server URL]` -> POST `/api/scopes/{id}/agent/tools/call` with
  `{name, arguments, mode, access}`; prints the observation's summary and data (compact),
  forwards `FNSCOPE_TURN_MODE`/`FNSCOPE_ACCESS`; the dispatcher rejects unknown access
  levels and mutating calls in plan mode, and after a successful mutating call runs a
  workspace rescan before returning so the UI resyncs (CLI shells do not ride the
  OpenCode SSE rescan path).
- `goal show` gains `--offset`, `--limit` (default bounded) and prints an outline +
  INCOMPLETE warning + paging recipe when the payload exceeds the inline budget.
- `plan get|upsert|delete`, `skill get`, `goal propose`, `draft edge`, `annotation reply`
  and `annotation progress` as small native verbs over existing store methods.
- `schema`/`draft` JSON input keeps inline/@file/stdin; `tool call` always supports file
  and stdin.

## 5. UI (`ui/src/ai/AiSettingsDialog.tsx`)

Model tab gains a "Tool mode" segmented control: MCP (default), CLI (test), Both, with
helper copy:

- MCP: Uses fnscope's MCP tool bridge. Full UI and permission integration.
- CLI: Unplugs MCP completely (zero MCP tool schemas) and instructs the assistant to use
  the `fnscope` CLI. Starts a fresh engine session.
- Both: Keeps MCP enabled and also exposes the CLI (experimental; MCP schemas still sent).

When the selected mode differs from the active mode, a warning says the next turn starts
a fresh engine session (the fnscope conversation archive stays intact). CLI/Both show the
resolved binary path or a red missing-binary reason. The assistant reply meta/session
metadata shows the mode badge (`MCP` / `CLI` / `Both`) and the export runtime carries it.

## 6. Tests

- ai_settings: missing toolMode -> mcp; cli/both round-trip; env override wins; invalid
  rejected.
- opencode: config omits mcp for cli and keeps it for mcp/both; PATH + scoping env set;
  engine id per mode; session isolation mcp -> cli -> mcp keeps the mcp binding.
- guidance: cli output has no `fnscope_*` MCP names, no tools.discover, no "fnscope MCP
  server"; includes --help discovery, completeness, propose-only, quoting note and the
  group index; mcp output keeps today's core lines.
- CLI: tool list/call parse + HTTP shape; goal show paging; env defaults.
- UI: selector renders/saves, warning, binary status, mode badge.

## 7. Live A/B run

Same fixture, prompt, model and thinking. One fresh session in mcp and one in cli; record
OpenCode DB / fnscope-trace.log evidence: 0 `mcp.call` events and 0 `fnscope_*` tools in
cli; step count, tool calls, step-1 uncached input, total uncached, cache reads, output,
reasoning, grand total, tool-output chars, wall time and workflow parity.

## Non-goals

See GRILL.
