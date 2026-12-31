# IMPL - provider retry UI projection

Status: Implemented

## Files

- New `ui/src/assistant/providerRetry.ts`: pure event-to-view parser and delay
  formatter.
- New `ui/src/assistant/ProviderRetryNotice.tsx`: waiting/resolved timeline row.
- Modified `ui/src/assistant/agentEvents.ts`: `ScopeEventStep.retry`, event
  cases, same-row replacement semantics.
- Modified `ui/src/assistant/AssistantStream.tsx`: renders retry row in
  `StepRow`.
- Modified `ui/src/assistant/turnMerge.ts`: keeps `ProviderRetrying` and
  `ProviderRetryResolved` transient frames live alongside `ThoughtDelta`.
- Modified `ui/scripts/test-lib.mjs`: projection, formatting, row merge,
  source-wiring and render assertions.
- `docs/concepts/provider-retry.md` UI projection note; this follow-up pack.

## Behavior notes

- `ProviderRetrying` attempt `N`/`M` displays the failed-request/retry ordinal
  from the locked event contract; delay formats as milliseconds below 1s and
  seconds otherwise.
- Consecutive waiting events share `provider-retry` row id and replace each
  other; `ProviderRetryResolved` replaces the wait row with the quiet reconnected
  marker.
- No persisted events are added; no backend or schema changes.
