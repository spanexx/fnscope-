# VERIFY — workspace UI

**Status:** implementation verified, awaiting the human PR/merge gate.
**Date:** 2026-11-27
**Branch:** `feature/workspace-ui` (local; `main` untouched)

## Gate evidence

Run in WSL Debian from the feature worktree.

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Rust | `cargo test --workspace` | green (includes `cargo test -p fnscope-server` = 26) |
| UI build | `bash ui/build.sh` | `dist/app.js` ~251 kB, `dist/app.css` ~37 kB, `dist/theme.js` |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (53 source files)` |
| UI self-test | `node ui/scripts/check-ui.mjs --self-test` | `UI_CHECK_SELFTEST_OK` |
| UI helpers | `npm --prefix ui test` | `# pass 5`, `# fail 0` — format, entry ranking, search ranking, trail |
| Release + smoke | `bash scripts/test-all.sh` | `MANIFEST_OK: 9 functions, 8 call edges`, `UI_CONTRACT_OK (9 functions)`, `SERVER_SMOKE_OK`, `ALL_TESTS_OK` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Culture self-test | `bash scripts/check-culture.sh --self-test` | `CULTURE_SELFTEST_OK` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`, `UI_CONTRACT_OK (2 functions)` |

## Recorded browser audit

`.reports/ui-workspace-audit.md`, screenshots under `.reports/ui-workspace-audit/`.
Scenarios 1–12 PASS or PASS with a recorded server-level check; Scenario 13
(deep links) is explicitly deferred by the PRD's own escape clause. No fake
delay, random duration or sample data is used: the invoke evidence includes a
real server duration and a `simulated: true` payload from the simulate scope.

**Post-audit typography polish (2026-11-27).** The type scale was raised once
(8–12 px labels to 10–14 px; headings to 18–22 px) after real-product feedback
that the UI required browser zoom at 100%. The 375 px header hides the wordmark,
the search placeholder is shortened, and long caller names truncate. Re-measured
at 375/768/1016/1440 with no horizontal overflow; screenshots were recaptured.

## Review and drift

- Independent reviews: J4 CLI PASS; J5 explorer PASS; J6 views PASS after one
  cosmetic fix (`f168c97`); J7 invoke PASS.
- Final integration review of `47f22ca` + `d3cf48a` returned **PASS** with
  `UI_CHECK_OK (52 source files, source only)`. Its one non-blocking finding
  (Escape in the mobile view menu could also close a docked drawer) is fixed in
  `8eb6a11`.
- Drift D-7 (Preview → Story) and D-9…D-12 (mobile view control, CSP inline
  script, literal `\u00b7`, fixture call edge) are Resolved in `docs/drift.md`.
- The culture gate caught a test-only absolute path in the CLI before commit;
  it is waived with a named test-input comment.

## Deferred / known limits

- Deep links (`#/scope/<id>/fn/<fnId>/<view>`) — deferred by PRD Scenario 13.
- Live Node invoke on the workspace fixture — both scopes are `simulate`; the
  server's Node tests and the earlier single-scope audit cover execution.
- A real zero-function scope was not produced by a fixture; the shared empty
  state is source-reviewed but not screenshotted.
- Bundled IBM Plex fonts are still pending; the product falls back to system
  fonts and loads no CDN asset.
- Cross-scope call resolution and multi-hop graphs are non-goals.

## Public surface

No `FnGraph`/`FnRecord`/`InvokeRequest`/`InvokeResponse` field was renamed or
removed. The workspace routes are additive; the legacy routes keep serving the
default scope. The no-workspace CLI path keeps the single-scope behaviour.

## Invoke drawer and run replay (2026-12-07)

- `npm --prefix ui test` -> 10 passed, including the JSON summary/highlighter and run-step state
  helpers.
- `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (65 source files)`.
- Browser on the installed Python fixture: `shout` replayed 5/5 steps with the header ring and
  status; `scale` with `NeedsFactor` / `{"factor":3}` returned `12`; the drawer expanded to 560px;
  no console errors.
- No Rust or API change; the full Rust suite remains 337 passed.

## Limits mitigation (2026-12-07, unreleased 0.10.0)

- `FnRecord.className` is optional and additive; a discovered method prefills the
  receiver class without a manual rename. Older manifests without the field still load.
- The drawer saves `{text, receiverOpen, receiverClass, receiverText}` under
  `fnscope-invoke-draft:<scope>:<function>`. Switching functions never mixes drafts;
  Reset clears the current draft and restores the manifest template.
- `useInvoke` posts to `.../invoke/stream` and renders the real NDJSON stage
  (`loading`, `preparing`, `running`) while the request is in flight; a server
  without the stream route falls back to the JSON route before the run starts.
- `npm --prefix ui test` in WSL -> 10 passed. `npm --prefix ui run build` ->
  `dist/app.js` 473,871 bytes and `UI_CHECK_OK`.
- Server evidence: `workspace::tests::invoke_stream_emits_stages_then_the_response`
  and the full `fnscope-server` suite -> 102 passed.
