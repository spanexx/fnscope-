# PRD-TRD — browser AI setup (0.4.0)

## Problem

The assistant and scan enrichment read environment variables. That requires a terminal, a restart,
and knowledge of several variable names. The user wants to configure the whole AI system directly
in the browser, simply and directly.

## Goal

One browser dialog owns the assistant and scan-enrichment provider: API URL, model, API key and an
automatic-enrichment choice. Saving applies the assistant immediately and the next CLI scan uses
the same values. A failed or absent provider is explained honestly.

## Non-goals

- Multiple saved provider profiles, model discovery or per-scope provider keys.
- Running a project-wide agent or changing the bounded assistant context.
- Returning the API key to the browser after it is saved.
- Starting a rescan from the settings dialog.

## Settings model

One local file, `ai.json`, beside the SQLite database by default:

- Windows: `%LOCALAPPDATA%\fnscope\ai.json`
- macOS: `~/Library/Application Support/fnscope/ai.json`
- Linux: `$XDG_DATA_HOME/fnscope/ai.json` or `~/.local/share/fnscope/ai.json`
- `FNSCOPE_AI_CONFIG` overrides the path for tests/unusual installs.

Saved JSON:

```json
{
  "baseUrl": "https://api.openai.com/v1",
  "model": "gpt-4o-mini",
  "apiKey": "…",
  "enrichScans": false
}
```

Precedence: saved file first; environment variables when no file exists; built-in defaults last.
The key can be absent for a loopback URL, in which case requests send `local`. The file is written
atomically with mode `0600` on Unix. It is local user data, not repository data.

## API (additive to 0.3.0)

### `GET /api/ai/settings`

```json
{
  "configured": true,
  "baseUrl": "http://127.0.0.1:11434/v1",
  "model": "qwen2.5-coder",
  "apiKeySet": false,
  "apiKeyHint": null,
  "enrichScans": true,
  "source": "saved"
}
```

`source` is `saved`, `environment` or `defaults`. `configured` is true when a key is saved or the
URL is loopback. The key itself is never serialized. An `error` field appears only when the saved
file could not be read.

### `PUT /api/ai/settings`

Request:

```json
{
  "baseUrl": "https://api.openai.com/v1",
  "model": "gpt-4o-mini",
  "apiKey": "sk-…",
  "clearApiKey": false,
  "enrichScans": false
}
```

- A blank or absent `apiKey` preserves a previously saved key.
- `clearApiKey: true` removes it.
- URL must be `http://` or `https://` with a host; model must be non-empty.
- Success returns the same view as `GET`, applies the assistant without restarting, and writes the
  shared config for the CLI.

### `DELETE /api/ai/settings`

Removes the saved file and falls back to environment variables or defaults. Returns the view.

### `POST /api/ai/test`

Makes one tiny model request (`Reply with OK.`) with no project source. Returns:

```json
{ "ok": true, "message": "OK", "latencyMs": 412.0 }
```

or `{ "ok": false, "error": "…", "latencyMs": 0.0 }` with 503 when unconfigured or 502 when the
provider fails. A provider failure keeps the provider's own message (for example a missing header
or an unavailable model) instead of replacing it with a bare status.

## CLI integration

- `run_scan` and `run_open` read the same file.
- `enrichScans: true` enables enrichment on the next scan/open when `--enrich` is absent, but only
  when the provider is configured.
- `--enrich` still works explicitly; `--model` still overrides the stored model.
- With no config, the existing environment-variable behavior and offline fallback remain.
- `fnscope scan --out` also reads the file, so portable artifacts can be enriched.

## UI

- A bot button in the top bar (`aria-label="AI setup"`) opens the dialog.
- The assistant panel's setup card has a "Set up AI" button, and its header has a gear button.
- Dialog fields: API URL, model, API key with show/hide, and "Use AI for scan enrichment".
- Shows readiness, source (`Saved in browser` / `Environment variables` / `Built-in defaults`) and
  a masked key hint.
- Primary action "Save & test" saves, applies immediately and calls `/api/ai/test`.
- "Reset saved" removes the file after confirmation.
- Saving while the assistant panel is open re-checks capability and hides the setup state.
- Local endpoint examples (Ollama, LM Studio) are shown under the URL field.
- Mobile: dialog fits 375px with no horizontal overflow.

## Security

- The API key is write-only from the browser's perspective.
- Existing Host/Origin guard and same-origin CSP still cover the routes.
- No key is logged. `ai.json` is owner-only on Unix.
- The test request contains no project source.
- The assistant's bounded context remains unchanged.

## Acceptance criteria

1. GET never returns the key; it returns `apiKeySet` and a four-character hint.
2. PUT validates URL/model and writes the file; a blank key preserves an existing one.
3. Saving applies to the assistant without a restart; health flips to configured.
4. DELETE removes the file and restores environment/default resolution.
5. `POST /api/ai/test` succeeds with a local OpenAI-compatible mock and fails honestly otherwise.
6. The next CLI scan with `enrichScans: true` and no `--enrich` makes enrichment calls.
7. The dialog is usable at desktop and 375px, opens from the top bar and the assistant setup card,
   traps focus, and closes with Escape.
