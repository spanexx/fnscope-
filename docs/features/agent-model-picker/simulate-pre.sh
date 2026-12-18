#!/usr/bin/env bash
# Pre-implementation simulation for the model-picker pack.
# Checks the PRD contract against the tree; expected to FAIL before implementation.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../../.." && pwd)"
cd "$REPO"

fail=0
check() { # label, command...
  local label="$1"; shift
  if "$@" >/dev/null 2>&1; then
    printf 'PASS %s\n' "$label"
  else
    printf 'FAIL %s\n' "$label"
    fail=1
  fi
}

check "catalog model option carries provider/source/free" \
  grep -q 'pub source: String' crates/fnscope-server/src/agent/curated.rs
check "opencode CLI models parser exists" \
  grep -q 'fn parse_opencode_models' crates/fnscope-server/src/agent/curated.rs
check "ai.json modelSource persisted" \
  grep -q 'pub model_source: String' crates/fnscope-server/src/ai_settings.rs
check "opencode native model routing" \
  grep -q 'fn native_model' crates/fnscope-server/src/agent/opencode.rs
check "shared UI model helpers" test -f ui/src/ai/models.ts
check "shared UI model browser" test -f ui/src/ai/ModelBrowser.tsx
check "settings modal tabs" grep -q "'Model'\|\"Model\"" ui/src/ai/AiSettingsDialog.tsx
check "composer model pill" grep -q 'ModelBrowser\|ModelPicker' ui/src/assistant/AssistantPanel.tsx
check "UI model helper tests" grep -q 'groupModels' ui/scripts/test-lib.mjs

if (( fail )); then
  printf '\nMODEL_PICKER_PRE_SIM_FAIL (expected before implementation)\n'
  exit 1
fi
printf '\nMODEL_PICKER_PRE_SIM_OK\n'
