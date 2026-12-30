# PRD-TRD — Model picker and compact AI settings

Pack: `agent-model-picker` (feature-pipeline follow-up to `docs/features/agent-os/` Layer 6).
Date: 2026-12-18.

## 1. Problem

The Layer 6 catalog (`agent/curated.rs`) built model options from the configured
OpenAI-compatible `/models` endpoint plus OpenCode's cached `/provider` payload. That cache is
empty until a sidecar turn has run, and the saved provider exposes one model id, so the dialog
showed a single model and `Thinking: Default`. The modal was also one long scroll (runtime,
catalog cards, provider, memory/scan, compaction), and the composer had no model/variant control.

## 2. Goals

1. Show the real model catalog of the engine the user runs. For OpenCode, read the installed
   CLI's `models --verbose` output: model id (`provider/model`), display name, provider id,
   free/paid cost, vision capability and resolved reasoning variants.
2. Let the user pick model and thinking in an OpenCode-style browser: search, `Recent` group,
   provider groups, provider sublabels, `Free` badges, current variant hint, right-side variant
   flyout (Default/Low/High/Max/...).
3. Put the same selection at the composer footer (model pill with Free badge + thinking
   dropdown), persisting immediately.
4. Turn AI Settings into a compact tabbed modal with fixed header/footer.
5. Keep routing honest: OpenCode-native models go directly to their OpenCode provider; provider
   models keep the fnscope provider path; external engines own their model choice.

## 3. Server contract (additive)

### 3.1 `GET /api/agent/catalog`

`ModelOption` gains:

```jsonc
{
  "id": "opencode/deepseek-v4.1-flash-free", // saved value
  "label": "DeepSeek V4.1 Flash 1214 Free",
  "provider": "OpenCode",                      // group label
  "source": "opencode",                        // "opencode" | "provider"
  "free": true,                                // zero input+output cost (OpenCode)
  "vision": true,                              // capabilities.attachment || input.image
  "thinking": ["low", "high", "max"]           // canonical order
}
```

- OpenCode source: `<resolved binary> models --verbose`, cached in `OpencodeManager` for 60 s.
  Parsing reads each `provider/model` header plus the following JSON object. Variant order is
  canonical: `none, minimal, low, medium, high, xhigh, max`, then unknown ids alphabetically,
  with `default` never listed. Provider label maps known ids (`opencode` -> `OpenCode`,
  `openai` -> `OpenAI`, `anthropic` -> `Anthropic`, `google` -> `Google`, `openrouter` ->
  `OpenRouter`) and title-cases the rest.
- Provider source: configured base URL `/models` plus the saved fallback model; provider label is
  the URL host (for example `opencode.ai`); variants keep existing provider/sidecar parsing.
- Dedupe by `id` (OpenCode first). When OpenCode is unavailable the list falls back to provider
  models only and never blocks longer than the CLI bound (8 s).
- `engines`, `current` unchanged.

### 3.2 `ai.json` `modelSource`

- `SavedAiSettings.modelSource` (camelCase `modelSource`, `#[serde(default)]`, omitted when empty)
  accepts `""`, `"provider"` or `"opencode"`. `""` and `"provider"` both mean the configured
  OpenAI-compatible provider; `"opencode"` means an OpenCode-native `provider/model` id. Loading a
  legacy file without the field yields `""`.
- `AiSettingsView` adds `modelSource`; `AiSettingsUpdate` adds optional `modelSource` (omitted
  preserves the saved value; invalid values -> HTTP 400).
- Built-in engine and scan enrichment keep using `baseUrl`/`model` as before.

### 3.3 OpenCode routing (`agent/opencode.rs`)

- `OpencodeProvider` gains `model_source: String`.
- When `model_source == "opencode"` and `model` contains `/`, `provider`/`model_id` are the two
  halves of the first `/`. The generated sidecar config omits the `fnscope` provider/model
  override, and the prompt body receives `model: {providerID, modelID}` plus `variant` from
  `thinking`.
- Provider-source models keep the current `fnscope/<model>` config and prompt model. The
  `FNSCOPE_OPENCODE_MODEL` env override still wins.

## 4. UI

### 4.1 Shared model browser (`ui/src/ai/ModelBrowser.tsx`)

- Presentational browser: search input (`Search models`), options list grouped into `Recent`
  (localStorage `fnscope.recentModels`, capped at 5) then provider groups, and a right variant
  panel. Row: check when selected, label, provider sublabel, `Free` badge, current variant label
  and chevron. The variant panel lists `Default` + thinking options for the hovered/focused row
  (or the selected model).
- Clicking a row with variants selects the model and keeps the browser open to choose a variant;
  clicking a variant selects both and closes. Clicking a row without variants selects Default and
  closes. Hover/focus updates the variant panel target.
- Provider filtering: `source === "opencode"` entries are offered only when the effective engine
  is `opencode`; `provider` entries are always offered. External engines render an explanatory
  note instead of the browser.
- Active saved-profile tabs resolve models from the live provider catalog for the active endpoint
  (`source === "provider"` entries whose provider is not the saved-profile label), relabel them
  under the profile name, and keep the selected provider model visible; stale saved ids are
  ignored while the live catalog reports ids the saved list never had. Pending profile tabs
  preview saved ids until activation, and saved ids remain the offline fallback when no live
  provider ids are reported.

### 4.2 Composer (`AssistantPanel.tsx` + `AssistantProvider.tsx`)

- Runtime context carries `aiSettings`, `catalog`, `saveModelChoice(model, thinking, modelSource)`.
- Composer footer shows, before the existing mode/access pills, a model pill (label + `Free`
  badge + chevron) opening the browser popover upward, and a thinking pill (`Default`/`High`/...)
  opening a small variant menu. Selecting persists via `PUT /api/ai/settings` with the full
  snapshot (base URL, enrich, budgets, runtime preference, model, thinking, modelSource) and
  updates local settings/vision/configured.

### 4.3 AI Settings modal (`AiSettingsDialog.tsx`)

- Header fixed: operator mark, `AI Settings`, status pill, close.
- Tabs: `Model` (default), `Provider`, `Memory`.
  - `Model`: runtime segmented control, active-engine line, compact 2-column engine status grid
    (OpenCode row offers Install when missing), inline model browser (`h-[260px]`), and an
    explicit Thinking segmented row when the selected model has variants.
  - `Provider`: API URL + API key (show/hide), with a note that OpenCode-native models use
    OpenCode's own provider configuration.
  - `Memory`: scan enrichment toggle, fnscope prompt budget (or managed-by-engine note),
    compaction mode.
- Footer fixed: Reset (left), Save & Test (right); error/notice above it.
- Save sends `modelSource` from the selected option (falling back to the loaded setting).

### 4.4 Provider profile model resolution (2026-12-30)

- When a provider profile is active (for example OpenRouter), the composer trigger and picker use
  the same `composerPickerModels` scoped list from `ui/src/ai/profileModels.ts`: live provider models for the active endpoint win
  over stale saved ids, are grouped under the profile name, and preserve their live reasoning
  variants. The trigger resolves its option from that scoped list so title and reasoning match
  the picker.
- Choosing a provider preset or changing the base URL replaces the draft's old provider model
  ids instead of merging them; fetching `/models` replaces the saved list (keeping the current
  model only when it is returned).
- Pending profile tabs preview only their saved models until activation completes; offline or
  custom endpoints without live provider ids still fall back to saved models.

## 5. Pure helpers (`ui/src/ai/models.ts`)

`filterModels`, `groupModels` (Recent + provider), `sourceModelsFor`, `variantLabel`,
`selectionForModel`, `recordRecentModel`, `readRecentModels`, `writeRecentModels`,
`currentModelOption`, `activeVariantLabel`. All DOM-free and unit-tested in
`ui/scripts/test-lib.mjs`.

## 6. Acceptance scenarios

1. OpenCode installed with `opencode/deepseek-v4.1-flash-free` (`variants: low/high/max`, cost 0):
   catalog returns that option with `free: true`, `thinking: ["low","high","max"]`,
   `source: "opencode"`, `provider: "OpenCode"`.
2. Dialog Model tab: typing `deepseek` filters to the model; choosing `High` in the variant panel
   sets model+thinking and Save persists both (`modelSource: "opencode"`).
3. Composer: model pill shows `DeepSeek V4.1 Flash 1214 Free` + `Free` badge; thinking pill shows
   `High`; picking `Low` persists immediately without opening the modal.
4. Built-in runtime: only provider models are offered; OpenCode-native models are hidden.
5. External engine (`codex` etc.): picker shows the external-owns-model note; nothing is saved.
6. Old `ai.json` without `modelSource` loads unchanged (provider source), old clients omitting
   `modelSource` preserve it.
7. Sidecar config for a native model contains no `fnscope` provider/model override; prompt body
   uses the native provider/model and `variant`.
