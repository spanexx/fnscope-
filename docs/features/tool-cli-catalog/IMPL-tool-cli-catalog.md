# IMPL - tool CLI catalog, batched describe and two-tier guidance

Pack: `tool-cli-catalog`
Route: feature-pipeline
Worktree: `feature/tool-mode-switch` (PR #69)
Contract: no HTTP change

## Phase 1 - Built-in cookbooks (fnscope-model, fnscope-store)
- [x] `skills/fnscope-cli.md` and `skills/fnscope-mcp.md` with `include_str!` constants.
- [x] `tool_mode_skills`, `builtin_skills`, `builtin_skill`, `is_builtin_skill_id`,
      `builtin_skill_in_mode`; folder slugs keep their own name.
- [x] Store list/get serve every builtin; update/delete reject them; `fnscope-` prefix reserved.
- [x] Tests: budgets, forbidden CLI terms, mode surfacing, slugs.

## Phase 2 - Server surfacing and guidance (fnscope-server)
- [x] `McpContext.tool_mode` from the effective setting; `build_registry` threads it to
      `GoalTool`, whose `skill.list` filters cookbooks by mode.
- [x] `guidance.rs`: CLI transport block shrunk to the transport facts, the 3-step loop,
      scoping, anti-probe rules and the selective load sentence; MCP and Both pointers added.
- [x] `catalog.rs`: `is_mutating` marker and `example_for` curated payloads.
- [x] Tests: CLI prompt ≤ 6,800 chars and zero MCP terms, no cookbook duplication, mode
      surfacing, examples executed against the real handlers.

## Phase 3 - CLI (fnscope-cli)
- [x] `tool list`: compact grouped output, `--group`, `--search`, CLI-mode UI hiding, hint.
- [x] `tool describe <name...>`: batched resolution, compact fields, examples, `--json`,
      suggestions, partial success exit code.
- [x] `tool call`: compact single-line JSON output, error hints preserved.
- [x] `FNSCOPE_TOOL_MODE` default; `skill list` mode filtering and read-only markers.
- [x] `fnscope-agent` dependency for the shared name resolver.
- [x] Tests: list budget and filters, describe resolution, types, examples, suggestions.

## Phase 4 - UI
- [x] Skills panel list row shows a `built-in` badge; delete already hidden for builtins.
- [x] UI tests/check/build.

## Phase 5 - Integration
- [x] `cargo fmt --all -- --check`.
- [x] `cargo test --workspace`.
- [x] `npm --prefix ui test`, `npm --prefix ui run check`, `bash ui/build.sh`.
- [x] `bash scripts/check-culture.sh`.
- [ ] Surfaces rebuilt/reinstalled and `bash scripts/check-surfaces.sh`.
- [ ] Browser A/B re-run for MCP and CLI with the new guidance.
- [ ] VERIFY, ledger, PR update.
