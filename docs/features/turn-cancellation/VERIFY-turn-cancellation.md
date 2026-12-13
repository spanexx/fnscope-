# VERIFY - turn cancellation and removed-project runs

## What was proven

| Claim | Evidence |
| --- | --- |
| A cancel before the first step stops without a model call | `fnscope-agent` test `a_cancelled_turn_seals_before_any_model_call`: `reason == Interrupted`, `Transcripts` empty, `ScopeSealed{reason:"interrupted"}` |
| A cancel during the model reply stops before the tool runs | `fnscope-agent` test `a_cancel_during_the_model_reply_stops_before_the_tool_runs`: a tool that panics on execution is never called; no `ActionProposed`/`Observation`; seal reason `interrupted` |
| The registry cancels only the matching root | `agent::runs::tests::cancel_only_touches_the_matching_root` |
| `end` cannot retire a newer run with a stale token | `agent::runs::tests::ending_with_a_foreign_token_keeps_the_live_entry` |
| Reusing a scope id cancels the previous token | `agent::runs::tests::reusing_a_scope_id_cancels_the_previous_token` |
| `POST /api/scopes/{id}/assistant/cancel` reports and cancels live turns | `tests::cancel_route_reports_and_cancels_live_turns_for_the_scope`: first call `cancelled: 1`, token cancelled; after `end`, `cancelled: 0` |
| `DELETE /api/scopes/{id}` cancels before forgetting | `tests::deleting_a_project_cancels_its_live_turn_before_forgetting`: token cancelled, `store.blueprint(root)` is `None`, delete returned 200 |
| The UI posts to the cancel route | UI test `cancelling a turn posts to the scope route and reports the live count`: URL `/api/scopes/project-abc/assistant/cancel`, method `POST`, count 2 |
| A compatibility scope makes no request | UI test `a legacy compatibility scope has no server turn to cancel` |
| Closing the page cancels the live turn | UI test `a page hide cancels through a beacon on the scope route` |
| The no-project HUD explains itself | `LiveOperatorHud` renders the No project open message and disables the composer when `assistant.scope` is null |

## Commands

- `cargo fmt --all -- --check`
- `cargo test --workspace` -> 681 passed, 0 failed
- `bash docs/features/turn-cancellation/simulate.sh` -> `TURN_CANCELLATION_SIM_OK`
- `npm --prefix ui test` -> 139 passed, 0 failed
- `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (149 source files)`
- `bash scripts/check-culture.sh`
- `bash scripts/check-changelog.sh --all`
- `bash scripts/check-release-notes.sh --all`

## Surface note

The UI change (Live Operator empty state, cancel-on-stop) reaches the Tauri app only after a
Desktop build and reinstall, per `docs/workflows/surface-checklist.md`. The behaviour under test
is server-side, so the pack is verified from the Rust and UI suites; the install step belongs to
the release/surface gate, not this pack.

## Not verified

- A live model run against a real provider: the tests use scripted model adapters, so no provider
  token was spent and no schema was written into a real project.
- Killing a provider request mid-flight: cancellation is observed at the next boundary by design.
- A server restart with live turns: the in-process registry simply disappears with the process.
