# Job board - built-in assistant parity run (2026-12-21)

Goal ledger: `.reports/goal-builtin-assistant-parity.md`
Worktree: `feature-builtin-assistant-parity` (base `main` @ `7ee1e4c`)
One primary orchestrator; every child runs `opencode-go/subq-savant-1.4-free#max` (operator restriction, A-3).

## Iteration 0 - baseline and audit

| ID | Job | Agent | Owned output | Status |
|---|---|---|---|---|
| S1 | Token accounting audit | general (SubQ #max) | `.reports/builtin-assistant-parity/scout-token-accounting.md` | complete |
| S2 | Tool loop, discovery, permissions audit | general (SubQ #max) | `.reports/builtin-assistant-parity/scout-tool-loop.md` | complete |
| S3 | Context, pruning, compaction, resilience audit | general (SubQ #max) | `.reports/builtin-assistant-parity/scout-context-compaction.md` | complete |
| S4 | Streaming, UX, safety audit | general (SubQ #max) | `.reports/builtin-assistant-parity/scout-streaming-ux.md` | complete |
| S5 | OpenCode v1.19.5 loop reference mapping | general (SubQ #max) | `.reports/builtin-assistant-parity/ref-opencode-loop.md` | running |
| B0 | Baseline hospitality run, built-in engine | orchestrator | `.reports/builtin-assistant-parity/baseline-run-1.md` | complete: INCOMPLETE (sealed `final` with open tasks) |

## Waves

| Wave | Branch | Root-cause class | State |
|---|---|---|---|
| W1 | `feature/builtin-assistant-parity` (`3af973e`, PR #70) | Premature final with open tasks -> bounded continuation nudge (no answer rewrite) | committed; live run 5->18 steps, sealed on an empty provider reply |
| W2 | `feature/builtin-parity-thought-lifecycle` (`3c51501`, PR #71) | Orphaned thought spinners -> implicit settle invariant + explicit retry completion | committed; 190 UI tests, 31 agent tests, live invariant probe |
| W3 | `feature/builtin-parity-usage-stream` (`126ac8a`, PR #73) | Stream usage frames + one disjoint-bucket convention | committed; 49 assistant tests, 190 UI tests, D-64 |
| W4 | `feature/builtin-parity-provider-retry` (`e3ed637`, PR #74) | Provider retry/backoff + bounded empty-reply retries | committed; 32 agent, 50 assistant tests |
| W5 | `feature/builtin-parity-permission-hardening` (`7d03aa1`, PR #75) | Destructive-shell guard + plan-mode isolation (live invoke, flow steps, task delegation) | done; 4 agent / 9 server permission tests |
| W6 | `feature/builtin-parity-turn-state` (`baa7a81`, `76ecc32`, PR #76) | Critic closure: archived turn status seals scopes, shell-guard bypasses closed, usage buckets re-derived | done; 191 UI, 50 assistant, 32 controller, 9 server tests; stack-top live run completed the task |
| W7 | `feature/builtin-parity-provider-wire` (`d9ba873`, `0de8a02`, `7afea49`, `5f4bb78`, `4aa332c`, `b3e6554`, `7a8e649`, PR #77) | Provider wire parity, live thought-row hoist fix, pinned foldable/closeable task panel | in review / unmerged; 53 assistant + 195 UI tests; hotel-10 14 steps / 229,350 total / 362.3 s / 0 empty retries, no stacked thought rows, fold/close verified |
| W8 | queued | Cache-stable prompt prefix + real budget enforcement | queued |
| W9 | queued | Tool-call robustness (`{}` coercion, alias dispatch, hints, discovery gating) + `upsertDraft` edge preservation | queued |
| W10 | queued | Cancel-aware approvals + Stop busy state (critic P1-1) | queued |
| W11 | queued | MCP bridge permission gating + remaining critic P2s | queued |

## Shared locks

- `docs/contract/rust-api.md` (orchestrator only)
- `docs/STATUS.md`, `docs/drift.md`
- `Cargo.toml`, `Cargo.lock`
- `.reports/goal-builtin-assistant-parity.md`
- `ui/dist` (rebuilt only by the orchestrator)

## Rules

- One writer per file; workers return reports, the orchestrator edits the branch.
- Every child gets an explicit model (SubQ #max, A-3).
- Reviewer and critics are separate read-only sessions (A-6 explains the single-model deviation).

## Iteration 1 - Scout 1 closure (2026-12-22)

| ID | Job | Agent | Model | Owned files | Status |
|---|---|---|---|---|---|
| W7-A | Provider wire gaps: output-limit adaptation, max_completion_tokens, no temperature, all-path logging, retry logs, BackendUsage.finish_reason | general | `opencode-go/subq-savant-1.4-free#max` | `crates/fnscope-server/src/assistant.rs` | done (64 assistant tests; committed `9878431`) |
| W7-B | Length-cutoff no-blind-retry, `Callable now` after conversation, built-in `agent_traces` rows (`model.step`, `turn.start/finish`) | general | `opencode-go/subq-savant-1.4-free#max` | `controller/{mod,tests}.rs`, `agent/model.rs`, `agent/run/mod.rs` | done (71 agent + 144 server agent tests; committed `9878431`) |
| SCOUT1-NATIVE | Opt-in native OpenAI message replay (`FNSCOPE_NATIVE_MESSAGES`) for A/B evaluation | general | `opencode-go/subq-savant-1.4-free#max` | `controller/contract.rs`, `controller/mod.rs`, `agent/model.rs`, `assistant.rs` | running |

Shared locks unchanged. Orchestrator integrates, runs cargo/UI/culture gates, then runs one clean
hospitality verification with logs and `agent_traces` retained.

## Iteration 2 - Scout 2 / Scout 3 planning (2026-12-22)

| ID | Job | Agent | Model | Owned output | Status |
|---|---|---|---|---|---|
| SUBVIEW | Live openable subagent view in isolated worktree `feature-subagent-view-live` | general | SubQ #max | `ui/src/assistant/*`, `ui/scripts/test-lib.mjs` | running |
| S2-VERIFY | Verify built-in vs OpenCode call sites, plan Scout 2 work packages | general | SubQ #max | `.reports/builtin-assistant-parity/scout2-verification.md` | done (built-in never calls sync_workspace; real double scan tool-internal + end-of-turn) |
| S3-AUDIT | Scout 3 call-site plan + 200k context/compaction read-only audit | general | SubQ #max | `.reports/builtin-assistant-parity/diag/scout-3-context-audit.md` | done (no clipping/compaction fired; classifier seam `tool.rs:153-212`; stub root cause missing project language) |
| S2-REVIEW | Read-only review of W7-FIX-B + native replay plan | explore | SubQ #max | report only | done (P1 stale usage merge fixed in `9878431`; native toggle plan) |
| S2-B | WP2 SQLite event batch API + rollback/concurrency tests (`feature-scout2-between-step`) | general | SubQ #max | `fnscope-store/src/lib.rs`, `run/sink.rs`, `trace.rs` | running |
| S3-A | Scout 3 WP-1 inline persistence confirmation + mutation classifier + WP-2 validation errors (`feature-scout3-step-count`) | general | SubQ #max | `fnscope-agent/src/tool.rs`, `mutation.rs`, `agent/tools/blueprint.rs`, `opencode.rs` delegation | running |
| PROMPT-AUDIT | Read-only prompt architecture/cache/compaction audit vs OpenCode v1.19.5 | general | SubQ #max | report only | running |

Next: commit/push Scout 1 (`feature/builtin-parity-provider-wire`, PR #77), then implement Scout 2
in isolated worktree stacked on Scout 1, then Scout 3 stacked on Scout 2. One writer per shared
file; controller/mod.rs is the main serial lock across S2 and S3.
- A red gate stops the wave; nothing stacks on red.
