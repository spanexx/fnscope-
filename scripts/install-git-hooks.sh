#!/usr/bin/env bash
# Installs the tracked pre-push verification gate into the shared hooks directory.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
SOURCE="$ROOT/.githooks/pre-push"
if [[ ! -f "$SOURCE" ]]; then
  echo "install-git-hooks: missing $SOURCE" >&2
  exit 1
fi

common_dir="$(git -C "$ROOT" rev-parse --git-common-dir)"
case "$common_dir" in
  /*) ;;
  *) common_dir="$ROOT/$common_dir" ;;
esac
hooks_dir="$common_dir/hooks"
mkdir -p "$hooks_dir"
install -m 0755 "$SOURCE" "$hooks_dir/pre-push"
echo "GIT_HOOKS_OK pre-push=$hooks_dir/pre-push"
