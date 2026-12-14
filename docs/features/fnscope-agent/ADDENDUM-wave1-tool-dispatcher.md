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
