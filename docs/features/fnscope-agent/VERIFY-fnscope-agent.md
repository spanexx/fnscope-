# VERIFY — modular ReAct agentic harness

## P0 — scope/event schema and historical projection

- **Store schema 9.** `agent_scopes` and `agent_events` are additive tables with cascade from
  `assistant_sessions`; `agent_events` has `UNIQUE(scope_id, seq)` and a per-scope index. A schema-7
  database migrates with projects and assistant history intact.
- **CRUD tests.** `agent_scope_and_event_rows_are_monotonic_and_seal_once` proves a scope opens in
  `build`, events get seq 1 then 2, `after=1` returns only seq 2, and a second seal cannot rewrite
  the original `final` reason. `agent_scopes_and_events_are_removed_with_their_session` proves the
  cascade.
- **Event route.** `GET /api/scopes/{id}/assistant/scopes/{scope_id}/events?after=` returns a scope
  and its events. `scope_events_project_historical_actions_and_prefer_live_rows` proves:
  - with no event rows, archived `actions_json` projects into `ScopeOpened`, `ActionProposed`,
    `Observation`, …, `ScopeSealed` and sets `"projected": true`;
  - once live rows exist, they win and the response carries `scope.status` and `"projected": false`.
- **Projection unit tests.** `agent::store::tests` cover primary/child id parsing, one-action and
  two-action projections, a pending action becoming `PermissionAsked` instead of `Observation`, and
  malformed/missing actions projecting nothing.
- **UI projection.** `ui/src/assistant/agentEvents.ts` maps events to clean scope rows and filters
  `ScopeOpened` / `ScopeSealed` into the header/footer. Historical turns render from projected
  events when hydration loads them and keep the action-chip fallback if the route is absent.
  `agent events project into clean scope rows` covers step/observation/diagnostics mapping.
- **Gates:** `cargo fmt --all -- --check` OK; `cargo test --workspace` 588 passed; `npm --prefix ui test`
  121 passed; `node ui/scripts/check-ui.mjs` `UI_CHECK_OK (141 source files)`; `bash ui/build.sh`
  rebuilt `ui/dist`; `bash scripts/check-culture.sh` `CULTURE_OK`.

### Deviations

- P0 does not yet write live events; it ships the durable tables, the route, the projection and the
  UI fallback. The server loop and SSE are P1.
- The event route is per scope, as specified. The UI fetches projected events only for assistant
  turns that already have actions, so a plain reply costs no extra request.
