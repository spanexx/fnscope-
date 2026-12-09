# IMPL — browser AI setup (0.4.0)

## Server

- `crates/fnscope-server/src/ai_settings.rs` (new)
  - `SavedAiSettings`, `AiSettings`, `AiSettingsUpdate`, `AiSettingsView`, `AiSource`.
  - Config path beside the SQLite database, with `FNSCOPE_AI_CONFIG` override.
  - Saved > environment > defaults resolution.
  - URL/model validation, atomic private writes, owner-only mode on Unix.
  - Key masking: `apiKeySet` plus a last-four hint; the key never serializes to the browser.
  - Unit tests for save/load, key preservation/clear, loopback without a key, bad URL and reset.
- `crates/fnscope-server/src/lib.rs`
  - `AiRuntime { settings, backend, error }` behind an `RwLock`.
  - Startup loads the shared file; `PUT`/`DELETE` reload the runtime in place.
  - `GET/PUT/DELETE /api/ai/settings`, `POST /api/ai/test`.
  - `GET /api/health` reads the current backend.
  - Existing assistant route reads the same runtime backend.
  - Tests cover key masking, immediate health update, reset, invalid URL, unconfigured test and
    blank-key preservation.
- `crates/fnscope-server/src/assistant.rs`
  - `OpenAiAssistant::from_provider(base_url, model, api_key)` for saved settings.
  - `from_env()` delegates to it.
- `crates/fnscope-enrich/src/lib.rs`
  - `CachedEnricher::with_cache_and_provider(cache, base_url, model, api_key)` so enrichment can
    use saved settings instead of environment variables.
- `crates/fnscope-cli/src/main.rs`
  - Loads `AiSettings` from the same config path.
  - `enrichScans` enables enrichment on the next scan/open when configured.
  - Explicit `--model` still overrides; explicit `--enrich` still works.
  - Error text now names browser setup first and environment variables second.

## UI

- `ui/src/lib/types.ts` — AI settings, update and test result types.
- `ui/src/api.ts` — `fetchAiSettings`, `saveAiSettings`, `resetAiSettings`, `testAi`; keeps server
  error text for validation failures.
- `ui/src/ai/AiSettingsDialog.tsx` — top-bar/setup-card dialog with URL, model, key, show/hide,
  enrichment checkbox, Save & test, Reset, readiness/source/key-hint disclosure, focus trap.
- `ui/src/ai/index.ts` — export.
- `ui/src/components/TopBar.tsx` — bot button labelled "AI setup".
- `ui/src/assistant/AssistantPanel.tsx` — setup card opens the dialog; header gear; re-checks
  capability when settings change.
- `ui/src/App.tsx` — owns dialog open state and a revision counter so the assistant refreshes.
- `ui/src/input.css` — no new global layout; the dialog uses Tailwind and the existing tokens.
- `ui/dist/app.js` and `ui/dist/app.css` — rebuilt.

## Decisions

- **One provider record, not two.** Assistant and enrichment share the saved values; separate
  provider forms would violate "the whole AI system" and make setup longer.
- **The browser cannot read the key back.** The API returns only a masked hint.
- **File beside the database.** A custom `--db` or `FNSCOPE_DB` keeps its AI settings in the same
  data directory, and `FNSCOPE_AI_CONFIG` remains available for tests.
- **Saved file wins.** Once the user saves, the file is the source of truth; environment variables
  are the fallback when no file exists.
- **Apply immediately, enrich on the next scan.** The server can rebuild the assistant backend in
  memory; scan enrichment necessarily runs in the CLI process, so the UI states that it applies to
  the next scan/open.
- **"Save & test" is one action.** It writes the settings and makes one tiny request, so a user
  learns immediately whether URL/model/key work.

## Provider diagnostics (0.5.1)

- The assistant HTTP backend and the enrichment backend read non-2xx response bodies and return
  the provider's `error.message` (or a short body excerpt) instead of a bare HTTP status.
- Both send `User-Agent: fnscope/<version>`. For `opencode.ai` endpoints they also send a stable
  per-process `x-opencode-session` header, which the OpenCode gateway requires for routing.
- Enrichment normalises a base URL to exactly one `/chat/completions` suffix, so saved browser
  settings work for enrichment as well as for the assistant.
- The AI setup dialog logs test, save and reset failures to the browser console and keeps the
  same message in its error box.

## Version

`0.4.0`, additive to the 0.3.0 assistant and 0.2.0 store. No graph schema, existing route, invoke
behavior or store schema changed. `0.5.1` is a patch on the same surface: it adds provider
diagnostics and OpenCode session headers without changing the settings file, routes or schema.

## Vision capability (2026-12-09, additive)

`AiSettingsView.vision` reports whether the effective model accepts image parts, using the
conservative `is_vision_model` allowlist. The assistant route enforces the same flag. Contract §24.
