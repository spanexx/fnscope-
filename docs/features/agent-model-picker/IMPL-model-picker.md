# IMPL — Model picker and compact AI settings

Branch: `feat/agent-model-picker` (off `main` at `1ee7ccb`).
Pack: `docs/features/agent-model-picker/`.

## Phase 0 — docs + pre-sim
- [x] `GRILL-model-picker.txt` locked
- [x] `simulate-pre.sh` (design simulation)
- [x] `PRD-TRD-model-picker.md`
- [x] `IMPL-model-picker.md` (this file)

## Phase 1 — server catalog + routing
- [x] `agent/curated.rs`: `ModelOption` gains `provider`/`source`/`free`; canonical variant order;
      `parse_opencode_models` for `models --verbose` output; `run_opencode_models` bounded CLI
      runner with `.cmd` shim support; provider host label; merge/dedupe.
- [x] `agent/opencode.rs`: cache CLI models (60 s) via `OpencodeManager::catalog_models`;
      `OpencodeProvider.model_source`; native `provider/model` routing in config + prompt body.
- [x] `ai_settings.rs`: `model_source` in saved/effective/view/update; validate/preserve; tests.
- [x] `lib.rs`: `agent_catalog` uses CLI models; `answer_in_scope` passes `model_source`.
- [x] Tests: curated parser/variants/free/merge; opencode native routing/config; ai_settings
      modelSource round-trip/preserve/reject.

## Phase 2 — UI helpers + model browser
- [x] `ui/src/lib/types.ts`: `AgentModelOption.provider/source/free`, `modelSource` on settings.
- [x] `ui/src/ai/models.ts`: pure filter/group/source/variant/recent helpers.
- [x] `ui/src/ai/ModelBrowser.tsx`: shared searchable grouped browser + variant panel + popover
      shell.
- [x] Thinking menu component for composer (inline variant menu in `AssistantPanel.tsx`).

## Phase 3 — modal + composer integration
- [x] `ui/src/ai/AiSettingsDialog.tsx`: fixed header/footer, `Model`/`Provider`/`Memory` tabs,
      compact engine grid, inline model browser, explicit thinking row, save `modelSource`.
- [x] `ui/src/assistant/AssistantProvider.tsx`: carry `aiSettings`, `catalog`,
      `saveModelChoice`.
- [x] `ui/src/assistant/AssistantPanel.tsx`: composer model pill + Free badge + thinking dropdown.
- [x] `ui/src/ai/status.ts` unchanged unless pill text needs the model source.

## Phase 4 — tests, build, verification
- [x] `ui/scripts/test-lib.mjs`: tests for model helpers (filter/group/source/variant/recent).
- [x] `bash ui/build.sh`; `npm --prefix ui test` (174 pass); `npm --prefix ui run check`.
- [x] `cargo fmt --all -- --check`; targeted Rust tests pass.
- [x] `cargo test --workspace` (full suite).
- [x] `bash scripts/check-culture.sh`.
- [x] Live WSL server: `/api/agent/catalog` returns OpenCode models with variants/free flags.
- [x] Pre/post sim written and reconciled into canonical `simulate.sh`.
- [x] Docs: drift D-49, ledger entry, contract §45; commit.
- [x] Three surfaces rebuilt/reinstalled and `bash scripts/check-surfaces.sh` passes.

## Delivery notes

- **2026-12-30 — active provider model resolution.** New `ui/src/ai/profileModels.ts`
  (`composerPickerModels`/`profileModelOptions`, re-exported through callers) now resolves an active profile from the live provider catalog (ignoring stale saved ids when
  live ids the profile never saved appear) while keeping saved-model offline fallback and
  pending-tab previews; `ModelBrowser` and `ComposerModelControl` resolve the selected option
  from the scoped list so reasoning variants match; `applyProviderPreset` and profile model
  fetching replace old provider ids instead of merging them. Verification: `npm --prefix ui test`
  and `npm --prefix ui run check` recorded in `docs/features/ai-profiles-and-panel-recovery/IMPL-ai-profiles-and-panel-recovery.md` and drift D-112.
