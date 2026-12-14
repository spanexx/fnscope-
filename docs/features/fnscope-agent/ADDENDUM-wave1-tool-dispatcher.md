# Addendum — Wave 1 unified tool contract (2026-12-14)

The locked `fnscope-agent` GRILL already requires: “Rust tool structs generate
JSON Schema; the same schema advertises the tool and validates arguments.”
Wave 1 implements that decision and removes the catalog/adapter schema split.

## Delivered

| Step | Files | Result |
|---|---|---|
| 0 golden fixtures | `crates/fnscope-server/src/agent/run/tests.rs`, `crates/fnscope-agent/src/tool.rs` | 41-name registry manifest, typed relation/todo schema assertions, six-tool execution trace fixture |
| 1 contract | `crates/fnscope-agent/src/tool.rs`, `src/tools.rs`, `src/lib.rs` | `ToolOrigin`, `ToolObservation`, `ToolContent`, `ToolHandler`, one `ToolRegistry`; recursive validation |
| 2 dispatcher | `src/controller/mod.rs`, `crates/fnscope-server/src/agent/run/mod.rs` | one validate → permission → execute → normalize path; one observation row per call |

## Typed schemas

`upsert_schema_spec()`, `upsert_draft_spec()` and `todo_write_spec()` derive
from private `serde` structs with `schemars::JsonSchema`. `inline_schema_refs`
flattens `$defs` before the schema reaches the provider. Relation items now
require `kind` and `targetSchemaId`; field items remain typed. `todo_write`
status is a closed `pending | in_progress | completed` enum.

## Dispatcher invariants

1. Unknown tool → `not_found` observation.
2. Schema failure → `validation` observation; no permission prompt, no handler.
3. Non-executable → `not_executable` observation (Wave 2 routes frontend tools).
4. Deny/rejected ask → `permission` observation.
5. Allowed call → `ActionStarted` → handler → `ToolObservation` with source,
   duration, structured data and transcript text.
6. The controller emits exactly one `Observation` or `ActionFailed` and one
   transcript row from that result.
7. Data larger than 50,000 characters is replaced by a bounded preview plus
   `metadata.truncated` and `fullChars`; raw payloads are never forwarded
   unbounded to the model.

`todo_write` and `tools.discover` are registered handlers. Discovery reads only
registry specs; the controller applies the returned names to its visibility
list. The legacy inline branches remain only for unit registries without
handlers; production always attaches them.

## Deliberately out of scope

- `ui.*` / `UiBridgeTransport` migration, frontend chip catalog parity.
- Draft→draft edge model migration (D-34).
- Loop/sealing correction (`todo_write` / `ScopeSealed` interaction).

## Verification

- `cargo test -p fnscope-agent --lib`: 50 passed.
- `cargo test -p fnscope-server --lib`: 253 passed.
- Full `cargo test --workspace` is the merge gate.
- Drift D-36 records the catalog/adapter split and its resolution.

# Addendum — Wave 2 unified tool bridge and loop sealing (2026-12-14)

Wave 2 finishes the frontend half of the same contract and removes the old
deferred/post-seal path.

## Delivered

| Step | Files | Result |
|---|---|---|
| 3 bridge transport | `crates/fnscope-server/src/agent/ui_bridge.rs`, `agent/tools/app.rs`, `run/mod.rs`, `crates/fnscope-agent/src/tool.rs` | async `UiBridgeTransport::execute(command, timeout)`; `SseUiBridge` emits `UiCommand`, waits up to 6 s for `POST .../ui-ack/{command_id}` and returns `bridge_timeout` cleanly; `app.*`, `ui.*`, `workspace.applyFix`, `terminal.send/read/open` are dispatcher-executed frontend tools |
| 4 frontend migration | `ui/src/App.tsx`, `ui/src/assistant/AssistantProvider.tsx`, `AssistantPanel.tsx`, `LiveOperatorHud.tsx`, `ui/src/lib/viewId.ts`, `crates/fnscope-agent/src/controller/ui_actions.rs`, `discovery.rs` | browser applies each `UiCommand`, awaits async handlers, flushes state and acknowledges with the refreshed snapshot; `blueprint` normalizes to `node`; `ui.*` are core tools; post-seal chip execution and `allowChip`/`cancelPending` are gone |
| 5 server manifest | `crates/fnscope-server/src/lib.rs`, `agent/catalog.rs`, `ui/src/api.ts`, `ui/src/lib/types.ts`, `ui/src/actions/types.ts`, `ui/src/App.tsx` | `GET /api/tools` exposes catalog `name`, `description`, `schema`, `origin`, `permission`; UI fetches it at startup and replaces chip argument rules; `workspace.applyFix` uses `{patch}` and `blueprint.wireEdge` uses `fnId`; missing workspace file schemas are in the catalog |
| 6 loop and sealing | `crates/fnscope-agent/src/controller/{contract,mod,guard,labels}.rs`, `crates/fnscope-store/src/lib.rs`, `ui/src/assistant/scopes.ts` | removed `actions[]`/deferred/unfinished paths; `todo_write` never blocks or rewrites a final reply; `ScopeSealed.reason` is `final | cancelled | step_limit | error | permission_denied`; repeat guard from 3 injects synthetic `Observation { ok:false }` and never seals; only `step_limit` ends continued repetition |

## Verification

- `ui.switchView {"view":"blueprint"}` normalizes to `node`; `ui.switchView` + `ui.selectBlock`
  each round-trip through the bridge and produce exactly one `Observation`; the turn seals
  `final` with the exact model text despite an `in_progress` todo
  (`ui_calls_are_bridged_acknowledged_and_observed_once_without_blocking_final`).
- 6 s timeout is covered by `SseUiBridge` tests and `a_bridge_timeout_becomes_a_typed_failure_observation`.
- Three identical calls produce a synthetic failed observation; continued repetition ends only at
  `max_steps` with `step_limit` (`a_duplicate_call_returns_a_visible_observation_not_a_seal`,
  `continued_repetition_only_ends_at_the_step_limit`).
- `GET /api/tools` assertions live in `tool_manifest_exposes_schema_origin_and_permission`; UI tests
  cover fetching/applying the manifest and the `applyFix`/`wireEdge` argument shapes.
- Full `cargo test --workspace`, UI tests, `UI_CHECK_OK`, `CULTURE_OK` and `SURFACES_OK` are the
  merge gates. Drift D-37 records the Wave 2 contract/code gap and its resolution.
