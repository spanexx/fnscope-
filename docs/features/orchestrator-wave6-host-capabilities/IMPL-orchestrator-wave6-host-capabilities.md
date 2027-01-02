# IMPL — Wave 6 Era B host-capability consent boundary

Status: Implemented policy seam (Wave 6).

- `crates/fnscope-store/src/store/host_capabilities.rs`: `HostCapabilityPolicy`, `HostCapabilityAudit`,
  `HostCapabilityAuthorization`, capability normalization, pattern matching, pure
  `evaluate_host_capability`, store get/set policy, authorize+audit, audit list.
- `schema.sql`: `host_capability_policy` singleton + `host_capability_audit`; schema version 42;
  tests part16/assistant_compactions moved to 42.
- `crates/fnscope-server/src/goals_parts/host_capability_routes.rs` mounted through
  `goals::strategy_router`: `/api/host/capabilities`, `/api/host/capabilities/policy`,
  `/api/host/capabilities/authorize`, `/api/host/capabilities/audit`.
- No OS capture/input/accessibility tools are registered; all responses carry
  `hostExecution: "not_present"`.

- `crates/fnscope-server/src/tests/part31.rs`: HTTP route test for default deny, policy save,
  allow/deny authorization, audit listing, kill switch, unknown capability 400, and explicit
  `hostExecution: "not_present"`.

Verification: store `tests::part32`, server `tests::part31`, full gates and surface install
recorded in `VERIFY-orchestrator-wave6-host-capabilities.md`.
