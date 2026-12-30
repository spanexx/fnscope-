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

### Delivery notes

- **2026-12-30 — detached panel close/resume (drift D-114).** `closePanelWindow()` closes panel
  windows natively; `App.tsx` routes detached assistant/terminal/inspector close, dock and
  move-to-background through it, hides detach/pop-out controls in panel windows, and
  `uiState.persist()` skips panel windows so the main window is the single state writer.
  `assistant/turnMerge.ts` + `assistant/windowSync.ts` merge hydration/SSE/snapshot turns by
  turn/event seq with validated snapshot handoff; `terminal/PtyTerminal.tsx`,
  `Terminal.tsx`, `useTerminalSessions.ts` auto-focus xterm in detached windows, force PTY when a
  session is selected, keep Cards runs alive on detach, cancel on explicit close/pagehide, and
  handle Cards Ctrl+C. Verification: `npm --prefix ui test` → 257 pass, 0 fail;
  `npm --prefix ui run check` → `UI_CHECK_OK (300 source files)`; `bash ui/build.sh`;
  `CULTURE_OK`; `MODULARITY_OK`.

- **2026-12-30 — active provider consistency (drift D-112).** New `ui/src/ai/profileModels.ts`
  (`profileModelOptions`, `composerPickerModels`) resolves the active profile against the live
  provider catalog and prefers live ids over stale saved ids, keeping offline saved fallback and
  pending-tab previews. `ui/src/ai/ModelBrowser.tsx` and `ui/src/ai/ComposerModelControl.tsx`
  resolve the selected option from the scoped list so title/reasoning match the picker.
  `ui/src/ai/profiles.ts` clears old ids on preset switch/base-URL edit and replaces fetched
  models; `ui/src/ai/ProviderProfilesPanel.tsx` uses those pure helpers. Verification recorded in
  `docs/drift.md` D-112.

## Deviations & surface honesty

- Origin pack was written after initial code edits (reconstructed from session evidence) and explicitly labelled as such.
- On Windows, `ui/node_modules` contains `@esbuild/win32-x64`, so `bash ui/build.sh` ran Tailwind in WSL and failed on esbuild; `ui/dist/app.js` was instead bundled via Windows Node + esbuild with the same production define, and the committed bundle matches UI source hash `b9419e7629ff4c92`.
- All four surfaces were rebuilt and reinstalled from commit `3fa3936` (CI run `51639754350` for Windows artifacts): WSL CLI, Windows CLI, Tauri desktop NSIS installer and browser bundle all carry UI source hash `b9419e7629ff4c92`; `bash scripts/check-surfaces.sh` returned `SURFACES_OK`.
- Verification run on the committed tree: `cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`, `npm --prefix ui run check`, `node scripts/check-desktop-acl.mjs`, `node ui/scripts/check-ui.mjs --self-test`, `bash scripts/check-culture.sh` (`CULTURE_OK`).
