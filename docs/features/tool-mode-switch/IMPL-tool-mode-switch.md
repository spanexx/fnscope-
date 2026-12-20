# IMPL - tool mode switch

Pack: `tool-mode-switch`
Route: feature-pipeline
Worktree: `feature/tool-mode-switch` (on main)
Contract: `docs/contract/rust-api.md` §55

## Phase 1 - Settings core (orchestrator)
- [x] `toolMode` in SavedAiSettings/AiSettings/View/Update; default mcp; validate; save merge.
- [x] `FNSCOPE_OPENCODE_TOOL_MODE` in OpencodeSettings::from_env + env-override flag in the view.
- [x] `cliAvailable`/`cliBinary`/`cliReason` in the view from fnscope binary resolution.
- [x] Tests: default, round-trip, env override, invalid, view masking.

## Phase 2 - Guidance (delegated: guidance slice; guidance.rs only)
- [x] `ToolMode` enum + `native_guidance_for`; `native_guidance_with` stays MCP.
- [x] Shared rules split from the tool-interface section.
- [x] CLI section per PRD (header, scoping, --help discovery, shell safety, playbook,
      UI unavailable, error recovery, milestones) and the Both section.
- [x] Tests: CLI has zero MCP names and includes every required rule; MCP unchanged.

## Phase 3 - Sidecar wiring (orchestrator; opencode.rs)
- [x] Config omits `mcp` in cli, keeps it in mcp/both.
- [x] PATH + FNSCOPE_DB/SCOPE/SERVER_URL/TOOL_MODE/TURN_MODE/ACCESS env for cli/both.
- [x] Mode-keyed engine session ids; `turn.start` trace carries toolMode.
- [x] compose_prompt mode-aware blurb.
- [x] Tests: config per mode, env, session isolation.

## Phase 4 - UI (delegated: ui slice; ui/src + ui tests)
- [x] Tool mode selector in the Model tab with helper copy and default MCP.
- [x] Fresh-session warning on change; CLI binary status line; env-override notice.
- [x] Mode badge in assistant meta/session metadata; export runtime field.
- [x] Tests in ui/scripts/test-lib.mjs.

## Phase 5 - CLI (delegated: cli slice; crates/fnscope-cli only)
- [x] FNSCOPE_DB / FNSCOPE_SCOPE defaults.
- [x] `tool list` and `tool call` over the REST dispatcher routes (JSON via inline/@file/stdin).
- [x] Bounded `goal show --offset/--limit` with outline + INCOMPLETE warning.
- [x] Native verbs: plan get/upsert/delete, skill get, goal propose, draft edge,
      annotation reply/progress.
- [x] Tests for parsing, HTTP payloads and paging.

## Phase 6 - Integration (orchestrator)
- [x] Gates: fmt, workspace tests, UI tests/check/build, culture.
- [x] Live A/B run (mcp vs cli) with the OpenCode DB + trace evidence table.
- [x] VERIFY, ledger, contract §55, CHANGELOG, surfaces, PR.
