#!/usr/bin/env bash
# Build and install the latest fnscope CLI from the current source tree (WSL Debian lane).
set -euo pipefail

echo "[fnscope reinstall] building release CLI (this may take several minutes)..."
cargo build --release -p fnscope

echo "[fnscope reinstall] installing CLI and daemon to ~/.local..."
cargo install --path crates/fnscope-cli --locked --force --root ~/.local
cargo install --path crates/fnscope-daemon --locked --force --root ~/.local

echo "[fnscope reinstall] installed version:"
~/.local/bin/fnscope --version
