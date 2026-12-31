# VERIFY - provider retry UI projection

Status: Verified for UI scope

- `providerRetryNotice` parses waiting and resolved payloads, formats delays
  (`250ms`, `4s`, `1.5s`, `30s`), and rejects malformed/zero payloads.
- `scopeEventStep`/`scopeEventSteps` map both event kinds onto one
  `provider-retry` row, waiting -> resolved replacement.
- `ProviderRetryNotice.tsx` renders `data-provider-retry="waiting"` /
  `"resolved"`, spinner, `Connection interrupted` and detail copy.
- `AssistantStream.tsx` routes `step.retry` to the notice.
- `turnMerge.ts` preserves both transient retry kinds without persisting them.
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`,
  `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh` run by
  orchestrator after commit; full workspace gate runs on the integration stack.
