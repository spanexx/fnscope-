#!/usr/bin/env bash
# Modularity gate: black-box single-responsibility ratchet for Rust/TS/JS/TSX/JSX
# sources under crates/, ui/src/ and apps/desktop/src-tauri/src/.
# Prints PASS/FAIL lines per violation, then MODULARITY_OK or MODULARITY_FAIL.
# Run: bash scripts/check-modularity.sh [--self-test]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=repo-root.sh
source "$SCRIPT_DIR/repo-root.sh"

# Target <=300-350 lines; this hard cap bounds legacy files not yet split.
MAX_LINES=450
MANIFEST_REL="scripts/modularity-debt.txt"
SELFTEST_TMPDIR=''

# Narrow cross-cutting primitives allowed to stay directly in ui/src/lib/.
# Anything else there needs a debt entry marked "boundary" until moved to its domain.
ALLOWED_LIB_FILES=(
  "format.ts"
  "viewId.ts"
)

is_allowed_lib_file() {
  local rel="$1" allowed
  for allowed in "${ALLOWED_LIB_FILES[@]}"; do
    [[ "$rel" == "ui/src/lib/$allowed" ]] && return 0
  done
  return 1
}

run_check() {
  local root="$1"
  local manifest="$root/$MANIFEST_REL"
  local failures=0 scanned=0 debt_count=0
  local -A ceiling=() kind=() seen=()
  local rel abs lines max entry_kind path extra
  local -a bad=()

  record_fail() {
    failures=$((failures + 1))
    bad+=("$1")
    printf '[FAIL] %s\n' "$1"
  }

  if [[ ! -f "$manifest" ]]; then
    record_fail "manifest: $MANIFEST_REL is missing"
  else
    while IFS=$' \t' read -r path max entry_kind extra; do
      [[ -z "${path:-}" || "$path" == \#* ]] && continue
      max="${max%$'\r'}"
      entry_kind="${entry_kind:-}"
      entry_kind="${entry_kind%$'\r'}"
      extra="${extra:-}"
      extra="${extra%$'\r'}"
      if [[ -n "${extra:-}" || -z "${entry_kind:-}" || ! "$max" =~ ^[0-9]+$ ]]; then
        record_fail "manifest: malformed entry: $path $max ${entry_kind:-} ${extra:-}"
        continue
      fi
      if [[ "$entry_kind" != "size" && "$entry_kind" != "boundary" ]]; then
        record_fail "manifest: unknown debt kind for $path: $entry_kind"
        continue
      fi
      if [[ -n "${ceiling[$path]+x}" ]]; then
        record_fail "manifest: duplicate entry: $path"
        continue
      fi
      ceiling["$path"]="$max"
      kind["$path"]="$entry_kind"
    done <"$manifest"
  fi

  # Ratchet guard: the manifest can only shrink relative to the base ref.
  # If the base has no manifest yet (bootstrap wave), a debt entry is only
  # allowed for a file that already existed in base at least as large.
  local base_ref="${MODULARITY_BASE_REF:-main}"
  if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    if ! git -C "$root" rev-parse --verify -q "$base_ref" >/dev/null 2>&1; then
      record_fail "base: git ref '$base_ref' not found; cannot verify the debt ratchet"
    else
      local -A base_ceiling=() base_exists=()
      local base_manifest bpath bmax bkind bextra
      local -a existing_paths=() base_tmp=''
      base_manifest="$(git -C "$root" show "$base_ref:$MANIFEST_REL" 2>/dev/null || true)"
      if [[ -n "$base_manifest" ]]; then
        while IFS=$' \t' read -r bpath bmax bkind bextra; do
          [[ -z "${bpath:-}" || "$bpath" == \#* ]] && continue
          bkind="${bkind%$'\r'}"
          bmax="${bmax%$'\r'}"
          [[ "$bmax" =~ ^[0-9]+$ ]] && base_ceiling["$bpath"]="$bmax"
        done <<<"$base_manifest"
      fi
      # One ls-tree + one archive instead of per-entry git invocations; the
      # old loop spawned ~272 git processes and made local runs take a minute.
      while IFS= read -r -d '' bpath; do
        base_exists["$bpath"]=1
      done < <(git -C "$root" ls-tree -r -z --name-only "$base_ref")
      for path in "${!ceiling[@]}"; do
        if [[ -n "${base_exists[$path]+x}" ]]; then
          existing_paths+=("$path")
        else
          record_fail "$path: new debt entry; file did not exist in base '$base_ref'"
        fi
      done
      if (( ${#existing_paths[@]} > 0 )); then
        base_tmp="$(mktemp -d)"
        if ! git -C "$root" archive "$base_ref" -- "${existing_paths[@]}" | tar -x -C "$base_tmp"; then
          record_fail "base: could not extract base '$base_ref' files for the ratchet comparison"
        fi
      fi
      for path in "${!ceiling[@]}"; do
        max="${ceiling[$path]}"
        [[ -n "${base_exists[$path]+x}" ]] || continue
        if [[ -z "$base_tmp" || ! -f "$base_tmp/$path" ]]; then
          record_fail "$path: base '$base_ref' could not be read for the ratchet comparison"
          continue
        fi
        base_lines="$(awk 'END { print NR }' "$base_tmp/$path")"
        if (( max > base_lines )); then
          record_fail "$path: debt ceiling $max is above the $base_lines lines in base '$base_ref'"
        fi
        if [[ -n "$base_manifest" && -n "${base_ceiling[$path]+x}" ]]; then
          if (( max > base_ceiling[$path] )); then
            record_fail "$path: debt ceiling raised from base ${base_ceiling[$path]} to $max"
          fi
        elif [[ -n "$base_manifest" ]]; then
          record_fail "$path: new debt entry not present in base manifest '$base_ref'"
        fi
      done
      [[ -n "$base_tmp" ]] && rm -rf "$base_tmp"
    fi
  fi

  local -a scan_roots=("$root/crates" "$root/ui/src")
  if [[ -d "$root/apps/desktop/src-tauri/src" ]]; then
    scan_roots+=("$root/apps/desktop/src-tauri/src")
  fi
  while IFS= read -r -d '' abs; do
    rel="${abs#"$root"/}"
    scanned=$((scanned + 1))
    seen["$rel"]=1
    lines="$(awk 'END { print NR }' "$abs")"
    if [[ -n "${ceiling[$rel]+x}" ]]; then
      max="${ceiling[$rel]}"
      entry_kind="${kind[$rel]}"
      if (( lines > max )); then
        record_fail "$rel: grew to $lines lines, debt ceiling is $max; split it instead"
      elif (( lines < max )); then
        record_fail "$rel: shrank to $lines lines below debt ceiling $max; tighten the manifest"
      elif (( max <= MAX_LINES )) && [[ "$rel" != ui/src/lib/* ]]; then
        record_fail "$rel: debt entry $max is within the $MAX_LINES cap; remove it from the manifest"
      elif [[ "$entry_kind" == "boundary" && "$rel" != ui/src/lib/* ]]; then
        record_fail "$rel: boundary debt only applies to ui/src/lib; move or fix the entry"
      elif [[ "$entry_kind" == "boundary" ]] && (( max > MAX_LINES )); then
        record_fail "$rel: boundary entry above the $MAX_LINES cap must use kind 'size' so the size ratchet applies"
      elif [[ "$entry_kind" == "size" && "$rel" == ui/src/lib/* ]] && (( max <= MAX_LINES )); then
        record_fail "$rel: within-cap lib debt must use kind 'boundary' (or move it to its domain)"
      fi
      if is_allowed_lib_file "$rel"; then
        record_fail "$rel: cross-cutting allowlisted lib file should not carry debt"
      fi
    else
      if (( lines > MAX_LINES )); then
        record_fail "$rel: $lines lines exceeds the $MAX_LINES hard cap; split it into one-responsibility modules"
      elif [[ "$rel" == ui/src/lib/* ]] && ! is_allowed_lib_file "$rel"; then
        record_fail "$rel: domain file in ui/src/lib; move it to its domain module or record boundary debt"
      fi
    fi
  done < <(
    find "${scan_roots[@]}" -type f \
      \( -name '*.rs' -o -name '*.ts' -o -name '*.tsx' -o -name '*.jsx' -o -name '*.js' \) \
      -not -path '*/node_modules/*' -not -path '*/target/*' -print0 | sort -z
  )

  for path in "${!ceiling[@]}"; do
    debt_count=$((debt_count + 1))
    if [[ -z "${seen[$path]+x}" ]]; then
      record_fail "$path: stale debt entry (file not found); remove it from the manifest"
    fi
  done

  if (( failures > 0 )); then
    printf 'MODULARITY_FAIL: %d violation(s); scanned %d files, %d debt entries\n' \
      "$failures" "$scanned" "$debt_count"
    return 1
  fi
  printf 'MODULARITY_OK: scanned %d files, %d debt entries (hard cap %d lines)\n' \
    "$scanned" "$debt_count" "$MAX_LINES"
}

run_self_test() {
  local tmp failed=0
  tmp="$(mktemp -d)"
  SELFTEST_TMPDIR="$tmp"
  trap 'rm -rf "${SELFTEST_TMPDIR:-}"' EXIT

  make_tree() {
    local dir="$1"
    mkdir -p "$dir/scripts" "$dir/crates/demo/src" "$dir/ui/src/lib" "$dir/ui/src/watchers"
    : >"$dir/scripts/modularity-debt.txt"
    printf 'pub fn ok() {}\n' >"$dir/crates/demo/src/lib.rs"
    printf 'export const ok = 1;\n' >"$dir/ui/src/lib/format.ts"
    printf 'export const rule = true;\n' >"$dir/ui/src/watchers/rules.ts"
  }

  make_tree "$tmp/clean"
  if ! run_check "$tmp/clean" >/dev/null 2>&1; then
    printf 'self-test: clean fixture should pass\n' >&2
    failed=1
  fi

  make_tree "$tmp/oversize"
  seq 1 "$((MAX_LINES + 1))" >"$tmp/oversize/crates/demo/src/lib.rs"
  if run_check "$tmp/oversize" >/dev/null 2>&1; then
    printf 'self-test: oversize file should fail\n' >&2
    failed=1
  fi

  make_tree "$tmp/boundary"
  printf 'export const domain = 1;\n' >"$tmp/boundary/ui/src/lib/drafts.ts"
  if run_check "$tmp/boundary" >/dev/null 2>&1; then
    printf 'self-test: unlisted ui/src/lib domain file should fail\n' >&2
    failed=1
  fi
  printf 'ui/src/lib/drafts.ts 1 boundary\n' >"$tmp/boundary/scripts/modularity-debt.txt"
  if ! run_check "$tmp/boundary" >/dev/null 2>&1; then
    printf 'self-test: recorded boundary debt should pass\n' >&2
    failed=1
  fi

  make_tree "$tmp/stale"
  printf 'export const domain = 1;\n' >"$tmp/stale/ui/src/lib/drafts.ts"
  printf 'ui/src/lib/drafts.ts 3 boundary\n' >"$tmp/stale/scripts/modularity-debt.txt"
  if run_check "$tmp/stale" >/dev/null 2>&1; then
    printf 'self-test: stale debt ceiling should fail\n' >&2
    failed=1
  fi

  make_tree "$tmp/debt"
  seq 1 "$((MAX_LINES + 50))" >"$tmp/debt/ui/src/watchers/large.ts"
  printf 'ui/src/watchers/large.ts %d size\n' "$((MAX_LINES + 50))" >"$tmp/debt/scripts/modularity-debt.txt"
  if ! run_check "$tmp/debt" >/dev/null 2>&1; then
    printf 'self-test: recorded size debt should pass\n' >&2
    failed=1
  fi
  seq 1 "$((MAX_LINES + 30))" >"$tmp/debt/ui/src/watchers/large.ts"
  if run_check "$tmp/debt" >/dev/null 2>&1; then
    printf 'self-test: shrunken debt must tighten the manifest\n' >&2
    failed=1
  fi

  make_tree "$tmp/missing"
  printf 'ui/src/watchers/gone.ts 10 size\n' >"$tmp/missing/scripts/modularity-debt.txt"
  if run_check "$tmp/missing" >/dev/null 2>&1; then
    printf 'self-test: missing debt path should fail\n' >&2
    failed=1
  fi

  if command -v git >/dev/null 2>&1; then
    make_tree "$tmp/ratchet"
    git -C "$tmp/ratchet" init -q
    git -C "$tmp/ratchet" config user.email "selftest@example.invalid"
    git -C "$tmp/ratchet" config user.name "Modularity Self Test"
    seq 1 "$((MAX_LINES + 100))" >"$tmp/ratchet/ui/src/watchers/existing.ts"
    git -C "$tmp/ratchet" add .
    git -C "$tmp/ratchet" commit -qm base
    git -C "$tmp/ratchet" tag base
    printf 'ui/src/watchers/existing.ts %d size\n' "$((MAX_LINES + 100))" >"$tmp/ratchet/scripts/modularity-debt.txt"
    if ! MODULARITY_BASE_REF=base run_check "$tmp/ratchet" >/dev/null 2>&1; then
      printf 'self-test: bootstrap debt for existing base file should pass\n' >&2
      failed=1
    fi
    seq 1 "$((MAX_LINES + 300))" >"$tmp/ratchet/ui/src/watchers/new.ts"
    printf 'ui/src/watchers/new.ts %d size\n' "$((MAX_LINES + 300))" >>"$tmp/ratchet/scripts/modularity-debt.txt"
    if MODULARITY_BASE_REF=base run_check "$tmp/ratchet" >/dev/null 2>&1; then
      printf 'self-test: new debt entry for a new file must fail\n' >&2
      failed=1
    fi
    rm -f "$tmp/ratchet/ui/src/watchers/new.ts"
    seq 1 "$((MAX_LINES + 200))" >"$tmp/ratchet/ui/src/watchers/existing.ts"
    printf 'ui/src/watchers/existing.ts %d size\n' "$((MAX_LINES + 200))" >"$tmp/ratchet/scripts/modularity-debt.txt"
    if MODULARITY_BASE_REF=base run_check "$tmp/ratchet" >/dev/null 2>&1; then
      printf 'self-test: raised debt ceiling above base size must fail\n' >&2
      failed=1
    fi
  fi

  if (( failed != 0 )); then
    printf 'MODULARITY_SELF_TEST_FAIL\n' >&2
    return 1
  fi
  printf 'MODULARITY_SELF_TEST_OK\n'
}

case "${1:-}" in
  --self-test)
    run_self_test
    ;;
  "")
    cd "$REPO_ROOT"
    run_check "$REPO_ROOT"
    ;;
  *)
    printf 'usage: %s [--self-test]\n' "$0" >&2
    exit 2
    ;;
esac
