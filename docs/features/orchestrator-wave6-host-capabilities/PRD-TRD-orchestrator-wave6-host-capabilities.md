# PRD-TRD — Wave 6 Era B host-capability consent boundary

Status: Implemented policy seam (Wave 6, 2027-01-02). Contract §73; decision 0017; drift D-159.
Host OS execution remains `NOT PRESENT`.

## Problem

Era B requires per-app allow/deny lists plus matching rules, revocation, audit, consent tiers,
preemption and kill-switch policy before any OS screen capture, input injection or accessibility
automation is built. None of that policy boundary or audit existed.

## Requirements

- Schema 42 `host_capability_policy` singleton and `host_capability_audit` tables.
- `HostCapabilityPolicy` defaults: `defaultConsent = "deny"`, capabilities false, kill switch false;
  `defaultConsent` accepts only `allow|deny`; allow/deny patterns normalized lower-case, trimmed,
  deduplicated, bounded (128 chars/256 entries).
- `screen_capture`, `input_injection`, `accessibility` flags; kill switch denies all.
- Matching: kill switch > capability enabled > deny list > allow list (when non-empty) >
  `defaultConsent`; patterns exact or trailing `*`.
- Every authorization creates an audit row; responses explicitly report `hostExecution:
  "not_present"`.
- HTTP: status, policy get/put, authorize, audit list; no host execution tools.

## Acceptance

1. Default policy denies all capabilities and reports `host_execution = not_present`.
2. Per-app allow exact/wildcard, deny precedence, default consent fallback and capability gate
   behave as specified; kill switch wins.
3. Audit rows record every allow/deny with newest-first listing.
4. Full `verify-local.sh`, CI and surfaces pass.
