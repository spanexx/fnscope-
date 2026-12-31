# VERIFY — watcher coordination and liveness

Status: Planned verification matrix for implementation.

## Functional cases

- [ ] Two watchers (`builtin-flow`, `builtin-planning`) both return a prompt for
      patch 3: one claim is scheduled; the other is recorded as `deduped` with
      owner `builtin-flow` (higher-priority deterministic finding).
- [ ] Patch 3 becomes `done` before countdown expiry: countdown cancels with
      `stale`/`satisfied`; no assistant turn starts.
- [ ] Plan revision or goal revision changes before dispatch: same cancellation.
- [ ] Two watchers propose different patches: first dispatches under the
      project lease; second waits, revalidates after the first turn, and
      dispatches only if still fresh.
- [ ] Same prompt/same freeform intent proposed twice (two seals): one active
      claim; duplicate is visible and does not create a countdown.
- [ ] A `halt` verdict still cancels all project countdowns and vetoes
      auto-continue.
- [ ] `maxConsecutiveTurns`, disabled profile and human preemption still block
      or cancel dispatches with their existing stop reasons.
- [ ] Manual Run check and human chat still execute and leave presence idle
      after completion.
- [ ] Server restart with a pending claim: startup expires claim with visible
      notice; no prompt replays.
- [ ] Concurrent dispatch attempts (two tasks same project) yield exactly one
      `running` claim; loser gets `Lost` and records `claim_lost`.

## Unit/integration evidence

- Store tests: atomic claim transaction, unique active-intent index, generation
  fencing, TTL expiry.
- Coordinator tests with injected clock/sleeper and fake engine/dispatcher.
- Presence tests for new states/stop reasons.
- UI tests for presence/dedupe/stale labels and no-overflow layout.
- Browser evidence: watcher strip shows one active owner; sibling shows deduped;
  no duplicate prompt in assistant transcript.

## Gates

- `cargo fmt --all -- --check`
- Targeted Rust tests for model/store/server watcher modules
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`
- `bash scripts/verify-local.sh` before push; install all four surfaces.
