#!/usr/bin/env bash
# Pre-implementation simulation for goal-concepts (design-time gaps, before code).
# Each check states the scenario the implementation must make true; missing
# symbols are recorded as expected gaps instead of failing the design step.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$ROOT"

missing=0
check() {
  local label="$1" pattern="$2"
  if grep -RqE "$pattern" crates ui/src 2>/dev/null; then
    printf 'PRESENT  %s\n' "$label"
  else
    printf 'GAP      %s\n' "$label"
    missing=$((missing + 1))
  fi
}

check "schema 20 goal and skill tables" 'CREATE TABLE IF NOT EXISTS goals'
check "goal model types" 'pub struct GoalRecord'
check "builtin skill" 'builtin-default'
check "plan patch model" 'pub struct PlanPatch'
check "goal routes" '/api/scopes/\{id\}/goals'
check "goal agent tools" 'goal\.proposeEdit'
check "goal context injection" 'Goal workspace:'
check "CLI goal import" 'GoalCommands|Commands::Goal'
check "UI goal dialog" 'GoalDialog'
check "clickable type links" 'typeLinks|onOpenType'

printf 'PRE_SIM_GAPS=%d\n' "$missing"
printf 'PRE_SIM_OK (design gaps recorded; expected non-zero gaps before implementation)\n'
