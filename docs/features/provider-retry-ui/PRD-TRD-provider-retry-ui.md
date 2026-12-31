# PRD-TRD - provider retry UI projection

Status: Implemented

## Problem

The backend now retries transient provider failures and publishes
`ProviderRetrying` / `ProviderRetryResolved` live frames, but the assistant UI
had no projection for them. A user losing internet would still see a silent
stall until retries exhausted.

## Contract

- `ui/src/assistant/providerRetry.ts` — pure facade:
  - `providerRetryNotice(kind, payload) -> ProviderRetryView | null`
  - `formatRetryDelay(delayMs)` (`400ms`, `4s`, `1.5s`)
  - Waiting view fields: `phase: "waiting"`, `label`, `attempt`, `maxAttempts`,
    `delayMs`, `reason`, `retries: 0`.
  - Resolved view fields: `phase: "resolved"`, `label`, `retries`.
  - Malformed/zero attempt/zero retries inputs return `null` (no row).
- `ui/src/assistant/agentEvents.ts` maps both event kinds to one
  `ScopeEventStep` with `id: "provider-retry"`, `retry: ProviderRetryView`,
  state `working` while waiting / `info` once resolved.
- `ui/src/assistant/AssistantStream.tsx` routes rows with `step.retry` to
  `ProviderRetryNotice` before other row types.
- `ui/src/assistant/ProviderRetryNotice.tsx` renders a bordered warn-tinted row
  with spinner, `Connection interrupted`, and the attempt/delay/reason line;
  resolved renders a quiet ok check with `Provider reconnected after N retries`.
- `ui/src/assistant/turnMerge.ts` preserves both retry event kinds as live
  transient frames alongside `ThoughtDelta` in `mergeTurnEvents`.
- Live-only semantics remain unchanged: no durable event row is written; after
  scope refresh the retry row disappears because durable events are
  authoritative.

## Non-goals

- No durable retry history or retry count in turn metadata.
- No reconnect/job resumption semantics (future persistent service pack).
- No settings toggle for retry attempts in this UI slice.
