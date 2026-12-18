#!/usr/bin/env bash
# Canonical simulation for the model-picker pack (reconciled from pre/post checks).
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../../.." && pwd)"
cd "$REPO"

step() { printf '\n== %s ==\n' "$1"; }

step "1. OpenCode CLI catalog parsing, canonical variants, free/vision and merge order"
cargo test -p fnscope-server agent::curated -- --nocapture

step "2. ai.json modelSource persistence, preserve and validation"
cargo test -p fnscope-server ai_settings::tests -- --nocapture

step "3. OpenCode native provider config and prompt routing"
cargo test -p fnscope-server agent::opencode::tests::provider_config -- --nocapture

step "4. Shared UI model helpers (filter/group/source/variant/recent)"
npm --prefix ui test

step "5. Additive contract and UI integration markers"
grep -q 'pub source: String' crates/fnscope-server/src/agent/curated.rs
grep -q 'pub model_source: String' crates/fnscope-server/src/ai_settings.rs
grep -q 'fn native_model' crates/fnscope-server/src/agent/opencode.rs
grep -q "role=\"tablist\"" ui/src/ai/AiSettingsDialog.tsx
grep -q 'ModelBrowser' ui/src/ai/AiSettingsDialog.tsx
grep -q 'ModelBrowser' ui/src/assistant/AssistantPanel.tsx
grep -q 'modelSource' ui/src/lib/types.ts
test -f ui/src/ai/models.ts
test -f ui/src/ai/ModelBrowser.tsx

printf '\nMODEL_PICKER_SIM_OK\n'
