#!/usr/bin/env bash
# Canonical simulation for the assistant session export.
#
# The pure export builder is the unit under test: it proves the mN ids, the
# resolved tool calls and the Markdown/JSON shapes without needing a browser.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"
cd "$repo_root/ui"

node --test --test-name-pattern="session export" scripts/test-lib.mjs
printf 'SESSION_EXPORT_SIM_OK\n'
