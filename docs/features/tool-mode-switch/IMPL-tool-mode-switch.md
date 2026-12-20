# IMPL - tool mode switch

Pack: `tool-mode-switch`
Route: feature-pipeline
Worktree: `feature/tool-mode-switch` (on main)
Contract: `docs/contract/rust-api.md` §55

## Phase 1 - Settings core (orchestrator)
- [ ] `toolMode` in SavedAiSettings/AiSettings/View/Update; default mcp; validate; save merge.
- [ ] `FNSCOPE_OPENCODE_TOOL_MODE` in OpencodeSettings::from_env + env-override flag in the view.
- [ ] `cliAvailable`/`cliBinary`/`cliReason` in the view from fnscope binary resolution.
- [ ] Tests: default, round-trip, env override, invalid, view masking.

## Phase 2 - Guidance (delegated: guidance slice; guidance.rs only)
- [ ] `ToolMode` enum + `native_guidance_for`; `native_guidance_with` stays MCP.
- [ ] Shared rules split from the tool-interface section.
- [ ] CLI section per PRD (header, scoping, --help discovery, shell safety, playbook,
      UI unavailable, error recovery, milestones) and the Both section.
- [ ] Tests: CLI has zero MCP names and includes every required rule; MCP unchanged.

## Phase 3 - Sidecar wiring (orchestrator; opencode.rs)
- [ ] Config omits `mcp` in cli, keeps it in mcp/both.
- [ ] PATH + FNSCOPE_DB/SCOPE/SERVER_URL/TOOL_MODE/TURN_MODE/ACCESS env for cli/both.
- [ ] Mode-keyed engine session ids; `turn.start` trace carries toolMode.
- [ ] compose_prompt mode-aware blurb.
- [ ] Tests: config per mode, env, session isolation.

## Phase 4 - UI (delegated: ui slice; ui/src + ui tests)
- [ ] Tool mode selector in the Model tab with helper copy and default MCP.
- [ ] Fresh-session warning on change; CLI binary status line; env-override notice.
- [ ] Mode badge in assistant meta/session metadata; export runtime field.
- [ ] Tests in ui/scripts/test-lib.mjs.

## Phase 5 - CLI (delegated: cli slice; crates/fnscope-cli only)
- [ ] FNSCOPE_DB / FNSCOPE_SCOPE defaults.
- [ ] `tool list` and `tool call` over the REST dispatcher routes (JSON via inline/@file/stdin).
- [ ] Bounded `goal show --offset/--limit` with outline + INCOMPLETE warning.
- [ ] Native verbs: plan get/upsert/delete, skill get, goal propose, draft edge,
      annotation reply/progress.
- [ ] Tests for parsing, HTTP payloads and paging.

## Phase 6 - Integration (orchestrator)
- [ ] Gates: fmt, workspace tests, UI tests/check/build, culture.
- [ ] Live A/B run (mcp vs cli) with the OpenCode DB + trace evidence table.
- [ ] VERIFY, ledger, contract §55, CHANGELOG, surfaces, PR.
