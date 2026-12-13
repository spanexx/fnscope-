#!/usr/bin/env bash
# Canonical simulation for turn cancellation.
#
# The unit under test is the cancellation contract: the controller stops at a
# step boundary, the registry only cancels the matching project, and a delete
# cancels before forgetting. No live model, no network, no listening socket.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"
cd "$repo_root"

# Rust lives on the WSL lane; keep the toolchain resolvable without a shell profile.
export PATH="$HOME/.cargo/bin:$PATH"

cargo test -p fnscope-agent a_cancel --quiet
cargo test -p fnscope-server agent::runs --quiet
cargo test -p fnscope-server cancel_route_reports --quiet
cargo test -p fnscope-server deleting_a_project_cancels --quiet

printf 'TURN_CANCELLATION_SIM_OK\n'
