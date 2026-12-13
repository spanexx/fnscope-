#!/usr/bin/env bash
# Validates a release-notes file before a tag can be published.
#
# Usage:
#   bash scripts/check-release-notes.sh v0.13.0
#   bash scripts/check-release-notes.sh 0.13.0
#   bash scripts/check-release-notes.sh --all
#
# A release is not optional documentation: scripts/release.sh refuses to tag without a
# valid file, and the Release/Desktop workflows fail before publishing. The file must be
# written from docs/releases/TEMPLATE.md and committed with the release.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"
cd "$repo_root"

fail() {
  printf 'release notes invalid: %s\n' "$*" >&2
  exit 1
}

check_file() {
  local version="$1"
  local file="docs/releases/v$version.md"

  [[ -f "$file" ]] || fail "missing $file (copy docs/releases/TEMPLATE.md and write the release)"
  [[ -s "$file" ]] || fail "$file is empty"

  local chars
  chars="$(wc -c <"$file" | tr -d ' ')"
  [[ "$chars" -ge 400 ]] || fail "$file is too short ($chars bytes); use the template"

  grep -q "^# fnscope v$version" "$file" || fail "$file must start with '# fnscope v$version'"
  grep -q '^## What changed' "$file" || fail "$file is missing '## What changed'"
  grep -q '^## Why' "$file" || fail "$file is missing '## Why'"
  grep -q '^## Verification' "$file" || fail "$file is missing '## Verification'"

  if grep -Eqi '\bTODO\b|\bTBD\b|<short headline>|<user-visible|<count>|<SIM_OK|<what was exercised>|vPREVIOUS|vX\.Y\.Z' "$file"; then
    fail "$file still contains template placeholders"
  fi

  printf 'release notes ok: %s (%s bytes)\n' "$file" "$chars"
}

if [[ $# -ne 1 ]]; then
  printf 'usage: %s <version|vX.Y.Z> | --all\n' "$(basename "$0")" >&2
  exit 2
fi

if [[ "$1" == "--all" ]]; then
  shopt -s nullglob
  files=(docs/releases/v*.md)
  shopt -u nullglob
  if [[ ${#files[@]} -eq 0 ]]; then
    printf 'release notes ok: no versioned notes yet\n'
    exit 0
  fi
  for path in "${files[@]}"; do
    version="$(basename "$path" .md)"
    version="${version#v}"
    check_file "$version"
  done
  exit 0
fi

version="${1#v}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  printf 'not a supported version: %s\n' "$1" >&2
  exit 2
fi
check_file "$version"
