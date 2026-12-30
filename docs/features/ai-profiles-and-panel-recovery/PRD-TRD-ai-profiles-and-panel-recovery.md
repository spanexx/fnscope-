# PRD-TRD — AI settings redesign, provider profiles and detachable panel recovery

Status: Reconstructed post-implementation (2026-12-24); paired with `D-70` and `D-71`.

## Problem

1. The AI Settings dialog (`max-w-[560px]`, top tab bar) crowded runtime, tool mode, agent catalog and model selection into a single tab and had poor visual hierarchy.
2. Detached pop-out panels (`assistant`, `terminal`, `inspector`) vanished after closing fnscope or a crash/shutdown: `App.tsx` ran its mount-only recovery effect before `hydrateUiState()` resolved from Tauri's `ui-state.json`, leaving `panels[id].mode === 'window'` with no native window.
3. `ai.json` stored only one endpoint/key/model; users could not save reusable provider profiles, fetch models per provider, or switch between saved providers and their models.

## Goals

- Redesign `AiSettingsDialog` into a two-column settings shell using shared `formStyles.ts` primitives and dedicated focused sections.
- Ensure no detached panel (`assistant`, `terminal`, `inspector`) can stay stranded in `window` mode after restart, shutdown, crash or missed WebView2 close event.
- Add additive provider profile CRUD, activation and `/models` fetching backed by `ai.json` with strict API-key masking.
- Surface quick profile switching inside both Model & Runtime settings and the assistant composer model picker popover.

## Non-goals

- Returning raw API keys to the browser or storing credentials in `localStorage`.
- Per-project provider keys (profiles remain per-user global beside the SQLite database).
- Changing the existing CLI/MCP/OpenCode request contracts or removing older `ai.json` compatibility.
- Automatically reopening popped-out native OS windows on boot (recovery docks orphaned panels back safely).

## Data model & API (additive; see contract §56)

`SavedAiSettings` (`ai.json`) gains optional:
- `profiles: Vec<ProviderProfile>` (`skip_serializing_if = "Vec::is_empty"`)
- `activeProfileId: String` (`skip_serializing_if = "String::is_empty"`)

`ProviderProfile` fields: `id`, `name`, `baseUrl`, `apiKey` (never serialized to browser), `model`, `thinking`, `models`.

`AiSettingsView` adds `profiles: Vec<ProviderProfileView>` (masked with `apiKeySet`, `apiKeyHint`, `loopback`, `active`) and `activeProfileId`.

New routes:
- `GET /api/ai/profiles` — lists masked profiles and `activeProfileId`.
- `POST /api/ai/profiles` — creates a profile (201 `{ profile, settings }`).
- `PUT /api/ai/profiles/{id}` — updates a profile, syncing live settings when active (200 `{ profile, settings }`, 404 unknown id).
- `DELETE /api/ai/profiles/{id}` — deletes a profile without wiping the active fallback config (200 `AiSettingsView`, 404 unknown id).
- `POST /api/ai/profiles/{id}/activate` — activates a profile with optional `{ model?, thinking? }` override and reloads runtime (200 `AiSettingsView`, 404 unknown id).
- `POST /api/ai/profiles/models` — fetches OpenAI-compatible `/models` (6 s timeout) using request URL/key or falling back to a saved profile's stored credentials; persists returned model ids when `profileId` is saved (200/502 `{ ok, models, profile?, error? }`).

`GET /api/agent/catalog` merges the active profile's saved `models` under the profile's name so offline/custom endpoints remain selectable.

### Active provider model resolution (2026-12-30)

- The composer resolves an active profile's models from the live provider catalog returned by
  `GET /api/agent/catalog` (provider entries not attributed to the saved-profile label),
  relabels them under the profile name, and prefers them over stale saved `profile.models` ids
  when the live endpoint reports ids the profile never saved. Saved models remain the fallback
  when no live provider ids exist and for pending profile-tab previews.
- The composer trigger and picker share that scoped list so the committed model title and
  reasoning variants stay consistent; choosing a provider preset or changing the base URL clears
  the previous provider's ids, and fetching `/models` replaces the saved list.

## Detachable panel recovery contract

- `ui/src/state/panelRecovery.ts` defines `panelWindowLabel`, `panelIdFromWindowLabel`, and `reconcilePanelModes(panels, openLabels)`.
- `ui/src/platform/desktop.ts` exposes `listPanelWindows()`, `focusPanelWindow(label)`, `createPanelWindow(...)`, `listenPanelClosed(onClosed)`, and `closePanelWindow()`.
- `apps/desktop/src-tauri/src/main.rs` registers `list_panel_windows` and `focus_panel_window` (allowlisted in `permissions/app.toml`) and emits `fnscope-panel-closed` on `WindowEvent::Destroyed` for `fnscope-panel-{assistant,terminal,inspector}`.
- `ui/src/App.tsx`:
  - Runs `reconcileOrphanedPanels()` only after `hydrated` is true and on main window `focus`.
  - Listens for native `fnscope-panel-closed` in addition to `BroadcastChannel` `panel-closed`.
  - Focuses an existing native window (or docks it back if missing) in `popOutPanel`, `toggleAssistant`, `openAssistantAt`, `mention`, and `onToggleTerminal`.

### Detached window behavior (2026-12-30)

- **Native close + single writer.** Panel windows close/dock/move-to-background via
  `closePanelWindow()` (`plugin:window|close`); detach and pop-out controls are hidden inside panel
  windows, and panel windows never persist shared `uiState` — the main window remains the sole
  persistence authority so a pop-out cannot overwrite `panels`/`terminalTab`/`terminalSessionId`.
- **Assistant resume.** The main window broadcasts a validated `fnscope-assistant-sync` snapshot
  (`sessionId`, turns, pending inputs, busy) with hello retry; detached panels merge snapshots,
  hydration and SSE events by turn/event seq instead of replacing earlier or live rows, and mirror
  main-window busy so queued sends behave consistently.
- **Detached terminal.** Detached terminal windows select the PTY tab, auto-focus xterm on mount
  and on window focus so `Ctrl+C` arrives as `\x03`; selecting a live session forces the PTY tab
  even if saved state pointed at Cards. Detaching/unmounting keeps a Cards run alive; explicit
  close and `pagehide` cancel it, and `Ctrl+C` in Cards cancels the active run.

## Security & compatibility

- Raw API keys never leave the server; blank key updates preserve the stored key, `clearApiKey: true` clears it.
- Older `ai.json` files without `profiles`/`activeProfileId` load cleanly with defaults.
- Older desktop binaries without `list_panel_windows` gracefully return `[]`, so recovery still works in the UI.
- `scripts/check-desktop-acl.mjs` keeps every invoked Tauri command aligned with `main.rs` and `permissions/app.toml`.

## Verification plan

- Unit tests: `cargo test -p fnscope-server` (profile CRUD/masking/activation, HTTP route test), `npm --prefix ui test` (`panelRecovery`, `ai/profiles`).
- Build/check: `npm --prefix ui run check:source`, `node scripts/check-desktop-acl.mjs`, UI bundle rebuild, `cargo fmt --all -- --check`, `bash scripts/check-culture.sh`.
- Surface check: document clearly which surfaces (browser bundle, WSL CLI, Windows CLI, Tauri desktop app) are rebuilt vs pending per `docs/workflows/surface-checklist.md`.
