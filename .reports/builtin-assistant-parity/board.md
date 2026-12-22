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
| W1 | `feature/builtin-assistant-parity` | Premature final with open tasks -> bounded continuation nudge (no answer rewrite) | implementing |
| W2 | (stacked on W1) | Token-accounting honesty (include_usage, one convention, failed-call usage, child usage) | brief dispatched |
| W3 | (stacked) | Native guidance parity for the built-in engine | queued |
| W4 | (stacked) | Provider resilience + real prompt budget + cache-stable prefix | queued |
| W5 | (stacked) | Tool-call robustness (malformed JSON, alias dispatch, hints, discovery gating) | queued |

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
- A red gate stops the wave; nothing stacks on red.
