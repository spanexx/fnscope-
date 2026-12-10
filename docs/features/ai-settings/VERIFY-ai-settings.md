# VERIFY — browser AI setup (0.4.0, 0.5.1 diagnostics)

**Status:** 0.4.0 released; the 0.5.1 provider-diagnostics patch is gated and released.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **296 passed, 0 failed** (parser 176, CLI 30, server 45, store 3, core 23, enrich 9, model 10) |
| AI settings tests | `cargo test -p fnscope-server ai_settings` | 9 passed (5 settings unit tests + 4 route tests) |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; `FIXTURE_SCAN_OK`; `SERVER_SMOKE_OK` |
| UI tests | `npm --prefix ui test` | 7 passed, 0 failed |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (57 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK`, including `ORIGIN_GATE` for `ai_settings.rs` and `ui/src/ai` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`; `UI_CONTRACT_OK (2 functions)` |

## Server and CLI tests

`cargo test -p fnscope-server` covers:

- saved settings win over environment values;
- the browser view contains `apiKeySet` and only a four-character hint, never the key;
- a blank key preserves a saved key and `clearApiKey` removes it;
- a loopback URL is configured without a key and sends `local`; hosts such as
  `localhost.example.com` are not treated as loopback;
- a remote URL without a key is not configured;
- invalid URLs and empty models are rejected;
- saving applies the assistant immediately (`/api/health` flips to configured);
- reset removes the file and returns to environment/defaults;
- the unconfigured test route returns 503 without making a request.

The CLI reads the same file. With `enrichScans: true` and no `--enrich`, a real scan of the sample
fixture produced:

```text
scanned 9 functions in 10 files
enrich: 0 cache hits, 9 misses, 9 API calls
stored 9 functions in 8 files in /tmp/fnscope-ai-scan.db
```

The captured enrichment request used `model: "mock-ai"` and the strict-JSON enrichment prompt,
proving the saved browser model reached the HTTP boundary.

## Real browser audit

Chrome headless via CDP against the real 0.4.0 release binary serving the two-scope fixture.
A local OpenAI-compatible mock on `127.0.0.1:4320/v1` stood in for a cloud provider; no project
source left the machine.

| Scenario | Result |
| --- | --- |
| No provider: assistant setup card | PASS; "Assistant setup", "Set up AI" button, question input disabled |
| Open setup from the assistant card | PASS; `#fnscope-ai-settings` dialog |
| Open setup from the assistant header gear | PASS; same dialog |
| Open setup from the top-bar bot | PASS; same dialog |
| Defaults before saving | PASS; `https://api.openai.com/v1`, `gpt-4o-mini`, enrichment unchecked, source "Built-in defaults" |
| Save URL, model, key and enrichment | PASS; badges `READY` and `SAVED IN BROWSER`, key hint `…1234`, key field blank after save |
| Key never returned | PASS; dialog and page contain no `sk-browser-test`; config file holds the key but the API view does not |
| `Save & test` | PASS; "Connected in 89 ms." |
| Assistant after save | PASS; setup card gone, quick prompts visible, input enabled |
| Ask a question | PASS; mock answer displayed with the context disclosure line; no key in the panel |
| Reset saved | PASS; "Saved settings removed.", source "Built-in defaults", config file gone, health back to unconfigured |
| Mobile 375 × 812 | PASS; dialog 351 px wide, inside viewport, no horizontal overflow |
| Console/runtime errors | none |
| Failed HTTP responses | none |

The desktop screenshot was captured in the temporary audit directory outside the repo. It is an
audit artifact, not a product asset or demo data.

## Fixed during verification

- **Parallel test collision.** The first full workspace run failed
  `ai_settings::tests::blank_key_preserves_saved_key_and_clear_removes_it` intermittently: the
  private-write temp name used only pid and wall-clock nanoseconds, so two concurrent tests could
  choose the same name. A process-wide atomic sequence now makes every temp name unique. The test
  passes in the full suite.
- **Favicon 404.** The workspace had no icon, so Chrome requested `/favicon.ico` and logged a 404.
  `ui/index.html` now carries an inline SVG favicon; the final audit recorded zero console errors
  and zero failed responses.

## Model availability

No real cloud model credential was available. The product is verified through its real HTTP path
with a local OpenAI-compatible mock; the key-masking behavior is covered by unit tests and by a
browser save with a test key that is never read back. A real cloud answer remains a user setup
step, not a code gap.

## 0.5.1 provider diagnostics

The OpenCode inference endpoint requires a session header and a model that exists on the chosen
endpoint. Direct `curl` confirmed the failure chain:

- no `x-opencode-session` -> `HTTP 400` `MissingSessionID`;
- session header plus `nemotron-3.5-lightning-free` on the Go endpoint -> `HTTP 400`
  "isn't included in OpenCode Go";
- session header plus `deepseek-v4.1-flash` on the Go endpoint -> `HTTP 200` with a completion.

Against fnscope's real `/api/ai/test`:

- saved Go URL/model/key -> `{"ok":true,"message":"OK"}`;
- the unavailable model -> `HTTP 502` with
  `provider returned HTTP 400: Model … isn't included in OpenCode Go…`, not a bare status.

The AI setup dialog was opened in Chrome against the real release binary. It showed the provider
message in its error box and logged
`[fnscope] AI test request failed: ApiError: provider returned HTTP 400: …` to the browser
console. The key input stayed blank and no key value appeared in the page.

Code coverage added:

- `cargo test -p fnscope-server`: 48 passed, including provider-message and OpenCode detection
  tests;
- `cargo test -p fnscope-enrich`: 11 passed, including one `/chat/completions` suffix and provider
  detail tests;
- `cargo test --workspace`: **304 passed, 0 failed**.

Release: `v0.5.1`. CI run `47065917463` and Release run `47065917637` passed; four archives plus
`SHA256SUMS` were published. Linux and Windows checksums matched, both installed binaries report
`fnscope 0.5.1`, and the installed Linux binary returned `{"ok":true,"message":"OK"}` from
`/api/ai/test` with the corrected OpenCode Go URL, model and key.

## Release

Version `0.4.0` is additive. The graph schema, store schema, existing routes, invoke behavior and
the bounded assistant context are unchanged. New routes and the `ai.json` file are additive.

- CI run `47039734230` on `9ce313d`: green.
- Release run `47039733821`: green; four archives plus `SHA256SUMS` published at
  `v0.4.0` (Windows x64, Linux x64, macOS Intel and ARM).
- Linux and Windows archive checksums matched `SHA256SUMS`; both installed binaries report
  `fnscope 0.4.0`.
- The installed Linux binary served `GET/PUT/DELETE /api/ai/settings`: defaults -> saved with
  `apiKeySet:true` -> defaults, and the raw response contained no test key.

## 0.16.0 - compact AI settings modal

- One header row with a computed status pill (`Ready · …last4`, `Ready · local`, `Browser only`, or `Needs setup`) replaces the old subtitle plus three badges. The key placeholder is masked and the field stays empty so a blank save preserves the saved key.
- API URL is full width with an inline `?`; Model and API Key share one two-column row. Provider and Memory & Scan are separated by a hairline instead of nested bordered boxes.
- Scan enrichment is a `role=switch` borderless row; context ceiling and compaction are segmented tracks with only the active option highlighted.
- The footer has a quiet Reset and the only primary CTA, Save & Test. All fetch/save/reset/test, key-preservation, `scope` and scoped `/assistant/session/settings` behavior is unchanged.
- Gate: 117 UI tests, `UI_CHECK_OK (138 source files)`, `CULTURE_OK`. Browser graphite: `Ready · local`, 50K/Deterministic active, switch off, zero console errors. Pure tests cover the status pill, loopback detection and masked key.
