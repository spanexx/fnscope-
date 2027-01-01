# 0017 - Wave 6 Era B host-capability consent boundary

Status: accepted 2027-01-02.

## Context

The master spec locks Era B host control as NOT PRESENT and says per-app allow/deny lists plus
matching rules, revocation, audit, consent tiers, preemption and kill-switch details must be
specified before Wave 6 (docs/orchestrator-master-spec.md:287-296,339).

## Decisions

- Schema 42 adds `host_capability_policy` singleton and `host_capability_audit`; defaults are
  defaultConsent `deny`, capabilities off, kill switch off; allow/deny patterns are case-insensitive
  exact or trailing `*`, normalized/bounded.
- Evaluation precedence: kill switch > capability enabled > deny list > allow list (non-empty
  requires match) > defaultConsent; unknown capability/empty app id errors.
- Every authorization audits allow/deny and returns `hostExecution: "not_present"`; HTTP policy
  status/get/put/authorize/audit routes are exposed, but no OS capture/input/accessibility tool or
  execution is added.

## Why

Shipping the policy/audit seam first gives one tested default-deny boundary with explicit consent
and kill-switch semantics without enabling dangerous host control. Keeping OS execution absent is
the honest, safe Wave 6 deliverable until platform capability implementations and UX are designed.

## Consequences

- Operators can configure per-app allow/deny lists and inspect audit rows; all decisions default
  deny and report no host execution.
- Real screen/input/accessibility implementation, desktop consent UX, hotkeys and OS sandboxing
  remain future work.
