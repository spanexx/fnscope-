#!/usr/bin/env bash
# Pull/build the local images used by FNSCOPE_SANDBOX=docker|podman.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"

runtime="${FNSCOPE_SANDBOX_RUNTIME:-docker}"

"$runtime" pull python:3.13-slim
"$runtime" pull node:22-bookworm-slim
"$runtime" pull golang:1.25-bookworm
"$runtime" build -t fnscope/rust-sandbox:0.10 -f "$repo_root/sandbox/rust.Dockerfile" "$repo_root/sandbox"

printf 'sandbox images ready: python, node, go, rust\n'
