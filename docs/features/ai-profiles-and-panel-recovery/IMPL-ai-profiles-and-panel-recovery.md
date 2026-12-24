# IMPL — AI settings redesign, provider profiles and detachable panel recovery

Status: Implemented (2026-12-24); origin pack reconstructed post-edit at operator request.

## Files changed

### Backend (`crates/fnscope-server`)
- `crates/fnscope-server/src/ai_settings.rs`
  - Added `ProviderProfile`, `ProviderProfileView`, `ProviderProfileUpdate`, `ActivateProfileRequest`, `normalize_profile_models`, `validate_profile_update`, `upsert_profile`, `delete_profile`, `activate_profile`, `save_profile_models`, `resolve_profile_endpoint`.
  - Extended `SavedAiSettings` with optional `profiles` and `active_profile_id` (`serde(default, skip_serializing_if = ...)`).
  - Extended `AiSettings` and `AiSettingsView` with `profiles` and `active_profile_id`.
  - Updated `save()` to preserve profiles and keep the active profile's `model`/`thinking` (and key) synced when saving against the same endpoint.
  - Added unit test `provider_profiles_round_trip_mask_keys_and_activate`.
- `crates/fnscope-server/src/agent/curated.rs`
  - Extracted `pub fn fetch_provider_models(base_url, api_key, timeout) -> Result<Vec<ModelOption>, String>` and reused it in `model_options()` (2 s timeout) and `/api/ai/profiles/models` (6 s timeout).
- `crates/fnscope-server/src/lib.rs`
  - Added routes `/api/ai/profiles`, `/api/ai/profiles/models`, `/api/ai/profiles/{id}`, `/api/ai/profiles/{id}/activate`.
  - Added handlers `ai_profiles_list`, `ai_profile_create`, `ai_profile_update`, `ai_profile_delete`, `ai_profile_activate`, `ai_profile_models`.
  - Updated `agent_catalog` to merge the active profile's saved `models`.
  - Added HTTP route test `ai_profiles_crud_activate_and_mask_keys`.

### Desktop shell (`apps/desktop`)
- `apps/desktop/src-tauri/src/main.rs`
  - Added `list_panel_windows` and `focus_panel_window` Tauri commands.
  - Added `on_window_event` emitting `fnscope-panel-closed` when a `fnscope-panel-*` window receives `WindowEvent::Destroyed`.
- `apps/desktop/src-tauri/permissions/app.toml`
  - Allowlisted `list_panel_windows` and `focus_panel_window`.

### UI (`ui/src`)
- `ui/src/lib/panelRecovery.ts` (new) — pure `panelWindowLabel`, `panelIdFromWindowLabel`, `reconcilePanelModes`.
- `ui/src/lib/desktop.ts` — added `listPanelWindows`, `focusPanelWindow`, `listenPanelClosed`.
- `ui/src/App.tsx` — gated orphan recovery on `hydrated`, added `focus` reconciliation and `listenPanelClosed`, added `ensurePanelReachable`, focused live pop-outs instead of failing silently, and rescued orphaned window-mode panels on toggle/open.
- `ui/src/lib/types.ts` — added `ProviderProfile`, `ProviderProfileUpdate`, `ProviderModelsResult`, and optional `profiles`/`activeProfileId` on `AiSettings`.
- `ui/src/api.ts` — normalized `profiles`/`activeProfileId` in `normalizeAiSettings` and added `createProviderProfile`, `updateProviderProfile`, `deleteProviderProfile`, `activateProviderProfile`, `fetchProviderProfileModels`.
- `ui/src/ai/profiles.ts` (new) — pure `PROVIDER_PRESETS`, `providerHostLabel`, `profileKeyLabel`, `mergeProfileModels`, `findActiveProfile`.
- `ui/src/ai/ProviderProfilesPanel.tsx` (new) — saved profile cards, quick `Use`, preset buttons, create/edit/delete form, `/models` fetch + manual add/remove chips, masked key handling.
- `ui/src/ai/AiSettingsDialog.tsx` — redesigned two-column modal (`Model & Runtime`, `Providers`, `Agents`, `Memory & Scans`, `Watchers`), quick profile pills, cleaner runtime/tool-mode/reasoning cards, dedicated Agents catalog tab.
- `ui/src/assistant/AssistantProvider.tsx` — exposed `activateProfile(profileId, model?)`.
- `ui/src/assistant/AssistantPanel.tsx` — added compact saved-provider switcher strip above `ModelBrowser` in the composer popover.
- `ui/scripts/test-lib.mjs` — added unit tests for `panelRecovery` and `ai/profiles`.
- `ui/dist/app.css`, `ui/dist/app.js` — rebuilt (see surface status below).

### Docs
- `docs/drift.md` — logged `D-70` and `D-71` before edits.
- `docs/contract/rust-api.md` — added §56 documenting provider profiles and `/api/ai/profiles*` routes.
- `docs/features/ai-profiles-and-panel-recovery/{GRILL,PRD-TRD,IMPL}-ai-profiles-and-panel-recovery.md/.txt` — this pack.

## Deviations & surface honesty

- Origin pack was written after initial code edits (reconstructed from session evidence) and explicitly labelled as such.
- On Windows, `ui/node_modules` contains `@esbuild/win32-x64`, so `bash ui/build.sh` ran Tailwind in WSL and failed on esbuild; `ui/dist/app.js` was then bundled via Windows Node + esbuild with the same production define. Re-check `ui/dist/index.html` stamp if running `scripts/check-surfaces.sh`.
- Per `docs/workflows/surface-checklist.md`, the WSL CLI, Windows CLI, and installed Tauri desktop app (`fnscope-desktop.exe`) are separate installs and must be rebuilt/reinstalled before claiming full 3-surface delivery.
