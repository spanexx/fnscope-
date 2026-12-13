#!/usr/bin/env bash
# Validates the committed CHANGELOG entry for a release.
#
# The changelog is part of the release contract: scripts/release.sh refuses to
# tag without it, CI validates it with the release notes, and the Release
# workflow checks it before publishing.
#
# Usage:
#   bash scripts/check-changelog.sh 0.18.0
#   bash scripts/check-changelog.sh v0.18.0
#   bash scripts/check-changelog.sh --all
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"
cd "$repo_root"

fail() {
  printf 'changelog invalid: %s\n' "$*" >&2
  exit 1
}

check_file() {
  local version="$1"
  local file="CHANGELOG.md"

  [[ -f "$file" ]] || fail "missing $file"
  [[ -s "$file" ]] || fail "$file is empty"
  grep -q "^# Changelog" "$file" || fail "$file must start with '# Changelog'"
  grep -q "^## v$version " "$file" || fail "$file is missing '## v$version'"

  local section
  section="$(awk -v heading="## v$version " '
    index($0, heading) == 1 { capture = 1; next }
    capture && /^## v[0-9]/ { exit }
    capture { print }
  ' "$file")"
  [[ -n "$section" ]] || fail "$file has an empty v$version section"
  local chars
  chars="$(printf '%s' "$section" | wc -c | tr -d ' ')"
  [[ "$chars" -ge 400 ]] || fail "$file v$version section is too short ($chars bytes)"
  grep -q '^- ' <<<"$section" || fail "$file v$version section has no bullet list"

  printf 'changelog ok: %s (v%s, %s bytes)\n' "$file" "$version" "$chars"
}

if [[ $# -ne 1 ]]; then
  printf 'usage: %s <version|vX.Y.Z> | --all\n' "$(basename "$0")" >&2
  exit 2
fi

if [[ "$1" == "--all" ]]; then
  [[ -f CHANGELOG.md ]] || fail "missing CHANGELOG.md"
  versions=()
  while IFS= read -r version; do
    [[ -n "$version" ]] && versions+=("$version")
  done < <(
    grep -oE '^## v[0-9]+\.[0-9]+\.[0-9]+' CHANGELOG.md | awk '{print $2}' | sed 's/^v//'
  )
  if [[ ${#versions[@]} -eq 0 ]]; then
    fail "CHANGELOG.md has no '## vX.Y.Z' sections"
  fi
  for version in "${versions[@]}"; do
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
