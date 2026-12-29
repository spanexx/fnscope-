# VERIFY — API workbench

Date: 2026-12-29
Lane: WSL Debian toolchain + Windows Chromium browser lane against a loopback hospitality mock.

## Automated gates
| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean (run as part of each build) |
| Store tests | `cargo test -p fnscope-store -- --test-threads=1` | **113 passed, 0 failed** |
| Workbench unit + HTTP tests | `cargo test -p fnscope-server api_workbench -- --test-threads=1` | **8 passed, 0 failed** (substitution, auth kinds, assertions, captures, scenario pass/fail skip, load stats, limits, store round-trip/masking) |
| Modularity | `bash scripts/check-modularity.sh` | `MODULARITY_OK: scanned 728 files, 59 debt entries (hard cap 450 lines)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (283 source files)` |
| UI tests | `node --test ui/scripts/test-lib.mjs` | **248 passed, 0 failed** |
| Server dev build | `cargo build -p fnscope` | `Finished dev profile` |
| Browser evidence server | `fnscope open tests/fixtures/sample_app --db <tmp>/test.db --host 0.0.0.0 --port 4316 --no-watch` | live on 4316, no console errors in final fresh-tab run |

## Browser lane (fresh Chromium tab, clean console)
Mock API: loopback hospitality server (`GET /rooms|/guests`, `POST /bookStay`, bearer-protected
`POST /checkInGuest|/checkOutGuest`, `DELETE /reservations/:id`, `?delay=` for slow-handler tests).

Locked hard known checks and observed results:
1. **Endpoints send** — baseUrl `http://127.0.0.1:4320`, `GET /rooms` → `200 OK`, JSON body shows
   `rm_101` available and `rm_102` available; response tabs Body/Headers/Trace/Code present;
   History footer records `send GET /rooms 200`.
   Screenshot: `.reports/api-workbench/evidence/endpoints-send-200.png`.
2. **Missing variable** — `GET /rooms?x={{nope}}` → inline error `unresolved variable {{nope}}`
   (not sent), then fixed path sends 200. UI CRUD exercised: New endpoint → Save → Delete with
   inline Confirm; list returns to saved endpoints.
3. **Auth profiles** — dialog lists `Local bearer`, `bearer · secret set`, secret field empty;
   `GET /api/scopes/default/api/auth` returns `secretSet: true` with no `secret` key.
   Screenshot: `.reports/api-workbench/evidence/auth-profiles-dialog.png`.
4. **Auth 401** — clearing auth on `POST /checkInGuest` and sending returns `401 Unauthorized`
   `{"error":"UNAUTHORIZED","message":"Bearer token required"}`; restoring `Local bearer` and
   saving returns 200 on the next valid step.
   Screenshot: `.reports/api-workbench/evidence/auth-401-unauthorized.png`.
5. **Scenario pass** — `Full stay`: GET /rooms → POST /bookStay (captures `reservationId=res_1`) →
   POST /checkInGuest → POST /checkOutGuest. Verdict `PASS 4/4`, `8/8` assertions, 1 capture,
   variables rail updates `reservationId=res_1`; step 2 shows header editor, capture chip
   `reservationId ← res_1`, assertion pills.
   Screenshot: `.reports/api-workbench/evidence/scenarios-full-stay-pass.png`.
6. **Scenario failure** — `Double booking fails`: step 1 books rm_101, step 2 overlapping stay gets
   409; verdict `FAIL 1/4`, step 2 red `failed · 5 ms`, steps 3–4 grey `skipped`, failure callout
   `Failed at step 2: status eq 201 failed: got 409` with body `ROOM_ALREADY_BOOKED`;
   “Open failing step” selects step 2 with red assertion pill `status eq 201 ✕`.
   Screenshot: `.reports/api-workbench/evidence/scenarios-double-booking-fail.png`.
7. **Scenario editing** — New scenario → Add step → set GET /health → Save → Run all gives
   `PASS 1/1` → Delete with inline Confirm removes it. Run step preview works and shows the
   target response (404 RESERVATION_NOT_FOUND when the mock state was reset).
8. **Load healthy (earlier idle run)** — `GET /rooms`, 20,000 virtual users, 64 workers:
   `20,000 / 20,000 simulated users`, 1,282 req/s, p50 30.3 ms, p95 154.2 ms, p99 322.4 ms,
   0 failed, verdict `HEALTHY`. Screenshot: `load-healthy-20k.png`.
9. **Load degraded + verdict** — `/rooms?delay=450`, 200 users, 32 workers: p50 453.6 ms,
   p95 517.2 ms, p99 535.9 ms, verdict `DEGRADED`, advice “Latency rises under load: profile the
   slowest handler step…”. Screenshot: `load-degraded-450ms.png`.
10. **Load validation + host contention** — 6,000,000 virtual users is rejected with
    `virtualUsers is capped at 5000000 per run`; a later 20,000/64 run while another build held
    the shared target directory returned `DEGRADED` p99 1210 ms (381 req/s), demonstrating the
    verdict reacts to real host/server pressure. Screenshot: `load-host-contention-degraded.png`.
11. **History** — rows for LOAD degraded, SCENARIO fail 1/4, SCENARIO pass 4/4, SEND 200.
    Screenshot: `.reports/api-workbench/evidence/history-session.png`.
12. **Persistence/restart** — server stopped and restarted against the same temp DB; all six
    endpoints, two scenarios and the auth profile were still listed and the `Full stay` run
    succeeded again with `PASS 4/4`.
12b. **One million simulated users** — `GET /fast`, 1,000,000 virtual users, 128 workers:
    - API run: 1,000,000 / 1,000,000 completed at 7,561 req/s, p50 14.1 ms, p95 32.5 ms,
      p99 52.2 ms, 0 failed, verdict `HEALTHY` (132 s).
    - UI run: 1,000,000 / 1,000,000 completed at 5,240 req/s, p50 18.6 ms, p95 53.1 ms,
      p99 97.4 ms, 0 failed, verdict `HEALTHY`.
      Screenshot: `.reports/api-workbench/evidence/load-million-healthy.png`.
    - Wrong-method run (`POST /fast` → 404 for every user): 1,000,000 simulated users,
      verdict `UNHEALTHY`, advice to inspect 4xx/5xx and add pooling/timeouts.
      Screenshot: `.reports/api-workbench/evidence/load-million-unhealthy-404.png`.
    - Full server lib suite after the change: `cargo test -p fnscope-server --lib -- --test-threads=1`
      → **566 passed, 0 failed**.
13. **Console/network cleanliness** — fresh tab console error list empty after the final
    send/scenario/load/history flow; all workbench routes under same-origin `/api/scopes/.../api`.

## Film
- Remotion recipe: `Remotions-videos/videos/fnscope-api-workbench/` (script, measured timings from
  8 silent clips, captions, scenes, sources.md, GRILL notes).
- Encode: `videos/fnscope-api-workbench/out/fnscope-api-workbench.mp4` — 36.4 s, 1920×1080, 30 fps,
  10.8 MB; `npm run proof` passed 6/6 with 8 stills viewed.
- Copy for this repo: `.reports/api-workbench/fnscope-api-workbench.mp4`.

## Known gaps (explicit follow-ups, not hidden)
- Scanning routes from existing frameworks and attaching to a user-run server command is not in
  this slice; the browser lane used a loopback mock API and manual endpoints.
- Route/server code generation from API nodes is not in this slice.
- Assistant catalog tools (`api.sendRequest`, `api.runScenario`, `api.loadTest`) are not registered
  yet because catalog/permission/model files are at debt ceilings; the HTTP routes and UI are the
  contract surface now.
- Load workers run as OS threads capped at 256; 5,000,000 virtual users is a request-count cap and
  a duration cap stops long runs early. Reports label simulated users vs in-flight workers honestly.
- Secrets are stored in the local SQLite database and masked from HTTP; OS keyring storage is a
  later hardening step.
