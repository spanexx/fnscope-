#!/usr/bin/env bash
# Post-implementation simulation for goal-concepts: runs the real store, server,
# agent, CLI and UI tests that prove each PRD scenario on the implemented tree.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$ROOT"

step() { printf '\n== %s ==\n' "$1"; }

step "1. Store schema 20 migration, goal approval, skills files, plan validation, forget"
cargo test -p fnscope-store goal -- --nocapture
cargo test -p fnscope-store skills_ -- --nocapture
cargo test -p fnscope-store schema_twenty -- --nocapture

step "2. HTTP routes round-trip goals, skills, plans and map 400/404"
cargo test -p fnscope-server goal_skill_plan_routes -- --nocapture

step "3. Unified registry tools, plan-mode reads and shared goal context"
cargo test -p fnscope-server agent::tools::goal -- --nocapture
cargo test -p fnscope-server agent::goal_context -- --nocapture
cargo test -p fnscope-server wave1_golden_tool_manifest -- --nocapture
cargo test -p fnscope-agent plan_mode_allows_reads -- --nocapture

step "4. CLI goal/skill/plan parsing"
cargo test -p fnscope goal_skill_and_plan_subcommands -- --nocapture

step "5. UI pure helpers (goal/skill/plan normalizers, clickable type resolution)"
npm --prefix ui test

step "6. Built UI assets and source discipline"
npm --prefix ui run check

printf '\nPOST_SIM_OK\n'
