#!/usr/bin/env bash
# Install a built fnscope.exe into the Windows user's ~/.local/bin so the
# `fnscope` command in PowerShell serves the same UI as the WSL CLI and app.
#
# Usage: bash scripts/install-windows-cli.sh <built-fnscope.exe>
# The exe usually comes from the Desktop workflow's `cli-windows-x64` artifact.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ui-source-hash.sh
source "$SCRIPT_DIR/ui-source-hash.sh"

exe="${1:-}"
if [[ -z "$exe" || ! -f "$exe" ]]; then
  printf 'usage: bash scripts/install-windows-cli.sh <built-fnscope.exe>\n' >&2
  exit 1
fi

if ! command -v powershell.exe >/dev/null 2>&1; then
  printf 'windows interop is unavailable; run this from WSL on Windows\n' >&2
  exit 1
fi

profile="$(powershell.exe -NoProfile -Command '$env:USERPROFILE' 2>/dev/null | tr -d '\r' || true)"
if [[ -z "$profile" ]]; then
  printf 'could not resolve the Windows profile directory\n' >&2
  exit 1
fi

dest_dir="$(wslpath -u "${profile}\\.local\\bin")"
mkdir -p "$dest_dir"
install -m 0755 "$exe" "$dest_dir/fnscope.exe"

printf 'installed %s\n' "$dest_dir/fnscope.exe"
"$dest_dir/fnscope.exe" --version || true
stamp="$(fnscope_embedded_ui_stamp "$dest_dir/fnscope.exe")"
printf 'ui stamp: %s\n' "${stamp:-none}"
printf 'expected: %s (run scripts/check-surfaces.sh to verify every surface)\n' \
  "$(fnscope_ui_source_hash "$(cd "$SCRIPT_DIR/.." && pwd)")"
