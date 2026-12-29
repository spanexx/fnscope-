#!/usr/bin/env bash
# Canonical post-implementation simulation for planning-watcher-flow.
# Proves every PRD-TRD scenario against the implemented store, server and UI.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$ROOT"

step() { printf '\n== %s ==\n' "$1"; }

step "1. Model: deterministic goal areas, quotes, progress, strategies"
cargo test -p fnscope-model planning_tests -- --nocapture

step "2. Store schema 34, built-in watchers, strategy catalog, work links"
cargo test -p fnscope-store part19 -- --nocapture

step "3. Server: Planning Watcher and implementation-flow watcher checks"
cargo test -p fnscope-server watchers::tests::planning_tests -- --nocapture

step "4. HTTP routes: goal areas, goalRefs validation, strategies, goal-state"
cargo test -p fnscope-server goal_skill_plan_routes -- --nocapture

step "5. Tool registry: strategy/change tools, plan goalRefs, annotations and tasks"
cargo test -p fnscope-server wave1_golden_tool_manifest -- --nocapture
cargo test -p fnscope-server plan_and_goal_examples_execute -- --nocapture
cargo test -p fnscope-agent controller::tasks -- --nocapture

step "6. UI normalizers, progress/coverage, plan tab wiring and watcher tools"
node --test ui/scripts/test-lib.mjs

step "7. UI source/dist check and modularity gate"
node ui/scripts/check-ui.mjs
bash scripts/check-modularity.sh

printf '\nPOST_SIM_OK\n'
