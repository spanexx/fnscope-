#!/usr/bin/env bash
# Post-implementation simulation for the Agent OS pack (canonical after reconcile).
#
# Runs the real store/kernel/driver/UI tests and checks the shipped files that prove
# each PRD scenario. Usage: bash docs/features/agent-os/simulate.sh
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../../.." && pwd)"
cd "$REPO"

step() { printf '\n== %s ==\n' "$1"; }

step "1. Engine kernel + external NDJSON adapter (detach OpenCode, plug another agent)"
cargo test -p fnscope-server agent::engine::tests -- --nocapture

step "2. Store engine_sessions mapping (schema 17, backfill/cascade)"
cargo test -p fnscope-store engine_sessions -- --nocapture
cargo test -p fnscope-store agent_trace -- --nocapture

step "3. OpenCode driver: provider settings, SSE thoughts/tools, permissions"
cargo test -p fnscope-server agent::opencode::tests -- --nocapture

step "4. MCP bridge exposes screen UI tools through the live bridge"
cargo test -p fnscope-server agent::mcp_bridge::tests -- --nocapture

step "5. Permission reply channel (shared UI route)"
cargo test -p fnscope-server agent::permission::tests -- --nocapture

step "6. UI: engine session shortening, trace/runtime export"
npm --prefix ui test >/tmp/agent-os-sim-ui.log 2>&1 || {
  tail -30 /tmp/agent-os-sim-ui.log
  exit 1
}
grep -E "^# (tests|pass|fail)" /tmp/agent-os-sim-ui.log | tail -3

step "7. Shipped surfaces of the kernel route"
grep -q '"/api/agent/engines"' crates/fnscope-server/src/lib.rs
grep -q '"/api/scopes/{id}/assistant/engine"' crates/fnscope-server/src/lib.rs
grep -q 'fn shutdown_all' crates/fnscope-server/src/agent/opencode.rs
grep -q 'fn prune_stale' crates/fnscope-server/src/agent/opencode.rs
grep -q 'fn cleanup_project' crates/fnscope-server/src/agent/engine.rs
grep -q 'fn cleanup_manager_owned_engines' crates/fnscope-server/src/agent/opencode.rs
grep -q 'serve --stdio' crates/fnscope-server/src/agent/opencode_health.rs
! grep -q '/api/agent/engines/opencode/install' crates/fnscope-server/src/routing.rs
printf 'SURFACE_WIRING_OK\n'

step "8. Culture gate"
bash scripts/check-culture.sh | tail -3

printf '\nAGENT_OS_SIM_OK\n'
