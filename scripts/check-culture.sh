#!/usr/bin/env bash
# Culture gate for the mechanically checkable rules in AGENTS.md and docs/ethics/*.
# Prints one PASS/FAIL line per check, then CULTURE_OK or CULTURE_FAIL: <reason>.
# No cargo, no network, no service starts, no long waits. Run: bash scripts/check-culture.sh
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=repo-root.sh
source "$SCRIPT_DIR/repo-root.sh"
cd "$REPO_ROOT"

FAILURES=()
WARNINGS=()
# Kept at top level so the EXIT cleanup trap can see it after self_test returns.
SELFTEST_TMPDIR=''

record_pass() { printf '[PASS] %s\n' "$1"; }
record_fail() { FAILURES+=("$1"); printf '[FAIL] %s\n' "$1"; }
record_warn() { WARNINGS+=("$1"); printf '[WARN] %s\n' "$1"; }

# Forbidden absolute-path shapes. Each literal below is the pattern being
# detected, so each line carries a waiver explaining why it contains one.
PATH_RE='(^|[^[:alnum:]])[A-Za-z]:\\' # culture-allow: absolute path: this regex detects drive-letter paths
PATH_RE+='|/mnt/c/Users/'            # culture-allow: absolute path: this literal is a forbidden WSL user path
PATH_RE+='|/home/'                   # culture-allow: absolute path: this literal is a forbidden Linux home path
PATH_RE+='|[A-Za-z]:/Users/'         # culture-allow: absolute path: this regex detects C:/Users style paths

# Forbidden process patterns. The literal is here so the gate can reject it.
PROCESS_RE='pkill -f|nohup|setsid' # culture-allow: process pattern: this regex names the forbidden patterns so the gate can detect them

PATH_WAIVER='culture-allow: absolute path'

# Documented exceptions: files that QUOTE real command output or describe the
# build lane itself, where an absolute path is evidence, not a configuration.
#   AGENTS.md                              - names the WSL repo path (the lane).
#   .reports/goal-build-fnscope.md         - verbatim orchestrator ledger.
#   .reports/ui-browser.md                 - verbatim browser audit.
#   .reports/reviews/*.md                  - verbatim review reports quote the
#                                            worktree path as proof of what was
#                                            inspected; directory rule so future
#                                            reports need no per-file edit.
#   docs/ethics/lessons.md                 - verbatim incident quotes.
#   docs/workflows/cross-environment-runner.md - verbatim cross-OS error text.
PATH_EXCEPTIONS=(
  'AGENTS.md'
  '.reports/goal-build-fnscope.md'
  '.reports/ui-browser.md'
  '.reports/ui-workspace-audit.md'
  'docs/ethics/lessons.md'
  'docs/workflows/cross-environment-runner.md'
)
# Directory-prefix exceptions, matched as "$f" == "$dir"*.
PATH_EXCEPTION_DIRS=(
  '.reports/reviews/'
  '.reports/ui-workspace-audit/'
  # Parity evidence reports quote real workspace paths and session ids as proof
  # of what was measured, exactly like the review reports above.
  '.reports/builtin-assistant-parity/'
)
# Glob exceptions: GRILL files quote user prompts and ledger output verbatim,
# so an absolute path inside one is quoted evidence, not a configuration.
# This waives ABSOLUTE_PATH only; CRLF enforcement still covers these files.
PATH_EXCEPTION_GLOBS=(
  'docs/features/*/GRILL*.txt'
)

# The single CRLF detector shared by the gate and its self-test. -U stops grep
# stripping CR before the match; iteration 17's green came from $"\r" instead.
detect_cr_files() {
  grep -rlU $'\r' -- "$@" 2>/dev/null || true
}

# All regular files under the repo, excluding dependency and build trees.
list_repo_files() {
  find "$REPO_ROOT" \
    -path "$REPO_ROOT/.git" -prune -o \
    -name node_modules -prune -o \
    -name target -prune -o \
    -type f -print0
}

# Tracked files plus staged/untracked-but-not-ignored source, text extensions only.
TEXT_FILES=()
while IFS= read -r -d '' f; do
  case "$f" in
    *.rs|*.md|*.txt|*.sh|*.toml|*.mjs|*.json|*.tsx|*.ts) TEXT_FILES+=("${f#./}") ;;
  esac
done < <(
  { git ls-files -z; git ls-files --others --exclude-standard -z; } \
    | grep -zE '\.(rs|md|txt|sh|toml|mjs|json|tsx|ts)$' \
    | grep -zvE '(^|/)(node_modules|target|\.git)/' \
    || true
)

check_crlf() {
  local -a hits=()
  if (( ${#TEXT_FILES[@]} > 0 )); then
    mapfile -t hits < <(detect_cr_files "${TEXT_FILES[@]}")
  fi
  if (( ${#hits[@]} > 0 )); then
    record_fail "CRLF: CR bytes in ${hits[*]}"
  else
    record_pass "CRLF: no CR bytes in ${#TEXT_FILES[@]} text files"
  fi
}

check_absolute_paths() {
  local -a offenders=()
  local f exception dir pattern skip bad_lines
  for f in "${TEXT_FILES[@]}"; do
    skip=0
    for exception in "${PATH_EXCEPTIONS[@]}"; do
      if [[ "$f" == "$exception" ]]; then skip=1; break; fi
    done
    if (( ! skip )); then
      for dir in "${PATH_EXCEPTION_DIRS[@]}"; do
        if [[ "$f" == "$dir"* ]]; then skip=1; break; fi
      done
    fi
    if (( ! skip )); then
      for pattern in "${PATH_EXCEPTION_GLOBS[@]}"; do
        if [[ "$f" == $pattern ]]; then skip=1; break; fi
      done
    fi
    (( skip )) && continue
    bad_lines="$(grep -nE "$PATH_RE" "$f" 2>/dev/null | grep -vF "$PATH_WAIVER" || true)"
    if [[ -n "$bad_lines" ]]; then offenders+=("$f"); fi
  done
  if (( ${#offenders[@]} > 0 )); then
    record_fail "ABSOLUTE_PATH: hardcoded path in ${offenders[*]}"
  else
    record_pass "ABSOLUTE_PATH: no unwaived drive/user/home paths"
  fi
}

# A process-pattern waiver counts only with a written explanation after the marker.
waived_process_line() {
  local line="$1" tail
  [[ "$line" == *'culture-allow: process pattern'* ]] || return 1
  tail="${line#*'culture-allow: process pattern'}"
  [[ "$tail" =~ [:-][[:space:]]*[^[:space:]] ]]
}

check_process_patterns() {
  local -a offenders=()
  local f line bad=0
  while IFS= read -r -d '' f; do
    case "$f" in *.sh) ;; *) continue ;; esac
    bad=0
    while IFS= read -r line; do
      if ! waived_process_line "$line"; then bad=1; break; fi
    done < <(grep -nE "$PROCESS_RE" "$f" 2>/dev/null || true)
    (( bad )) && offenders+=("${f#"$REPO_ROOT"/}")
  done < <(list_repo_files)
  if (( ${#offenders[@]} > 0 )); then
    record_fail "PROCESS_PATTERN: unwaived forbidden process pattern in ${offenders[*]}"
  else
    record_pass "PROCESS_PATTERN: no unwaived forbidden process pattern in scripts"
  fi
}

check_drift() {
  local drift='docs/drift.md'
  if [[ ! -f "$drift" ]]; then
    record_fail "DRIFT: $drift is missing"
    return
  fi

  declare -A ROW_STATUS=()
  local -a bad_status=()
  local id status
  while IFS=$'\t' read -r id status; do
    ROW_STATUS["$id"]="$status"
    case "$status" in
      Open|Awaiting\ decision|Resolved) ;;
      *) bad_status+=("$id=$status") ;;
    esac
  done < <(awk -F'|' '
    /^[[:space:]]*D-[0-9]+[[:space:]]*\|/ {
      id = $1; gsub(/^[[:space:]]+|[[:space:]]+$/, "", id);
      st = $(NF-1); gsub(/^[[:space:]]+|[[:space:]]+$/, "", st);
      print id "\t" st;
    }' "$drift")

  local -a bad_notes=() missing_rows=() resolved_rows=()
  for id in "${!ROW_STATUS[@]}"; do
    [[ "${ROW_STATUS[$id]}" == Resolved ]] && resolved_rows+=("$id")
  done
  while IFS= read -r id; do
    [[ -z "$id" ]] && continue
    if [[ -z "${ROW_STATUS[$id]+present}" ]]; then
      missing_rows+=("$id")
    elif [[ "${ROW_STATUS[$id]}" != Resolved ]]; then
      bad_notes+=("$id note says Resolved but row says ${ROW_STATUS[$id]}")
    fi
  done < <(grep -oE 'D-[0-9]+[[:space:]]*->[[:space:]]*Resolved' "$drift" | grep -oE 'D-[0-9]+' || true)

  if (( ${#bad_status[@]} > 0 )); then
    record_fail "DRIFT_STATUS: invalid status cell ${bad_status[*]}"
  else
    record_pass "DRIFT_STATUS: all ${#ROW_STATUS[@]} rows have a valid status cell"
  fi
  if (( ${#bad_notes[@]} > 0 )); then
    record_fail "DRIFT_NOTE: ${bad_notes[*]}"
  else
    record_pass "DRIFT_NOTE: every '-> Resolved' note matches a Resolved row"
  fi
  # Warnings, not failures: a note may quote another file or a superseded
  # revision, and a Resolved row may carry its proof in a 'Verified by:' note
  # rather than the literal '-> Resolved' form. A human decides those cases.
  if (( ${#missing_rows[@]} > 0 )); then
    record_warn "DRIFT_NOTE: '-> Resolved' for ${missing_rows[*]} with no row in this file (quoted or superseded?)"
  fi
  if (( ${#resolved_rows[@]} > 0 )); then
    local id2 seen=0
    for id2 in "${resolved_rows[@]}"; do
      grep -qE "$id2[[:space:]]*->[[:space:]]*Resolved" "$drift" && seen=1
      (( seen )) || record_warn "DRIFT_ROW: $id2 is Resolved with no '-> Resolved' note (check for 'Verified by:')"
      seen=0
    done
  fi
}

check_doc_headings() {
  local -a offenders=()
  local f
  while IFS= read -r -d '' f; do
    if [[ ! -s "$f" ]]; then
      offenders+=("${f#"$REPO_ROOT"/} (empty)")
    elif ! grep -q '^# ' "$f"; then
      offenders+=("${f#"$REPO_ROOT"/} (no top-level heading)")
    fi
  done < <(find "$REPO_ROOT/docs" -type f \
    \( -path '*/ethics/*.md' -o -path '*/workflows/*.md' -o -path '*/concepts/*.md' \) -print0)
  if (( ${#offenders[@]} > 0 )); then
    record_fail "DOC_HEADING: ${offenders[*]}"
  else
    record_pass "DOC_HEADING: every ethics/workflows/concepts doc is non-empty with a '# ' heading"
  fi
}

check_contract_symbols() {
  local -a symbols=(FnGraph DiscoveredFn BodyAnalysis ScanOptions InvokeResponse) missing=()
  local s
  for s in "${symbols[@]}"; do
    if ! grep -rlF "$s" "$REPO_ROOT/crates" --include='*.rs' >/dev/null 2>&1; then
      missing+=("$s")
    fi
  done
  if (( ${#missing[@]} > 0 )); then
    record_fail "CONTRACT_SYMBOL: missing from crate sources: ${missing[*]}"
  else
    record_pass "CONTRACT_SYMBOL: all ${#symbols[@]} key symbols present in crate sources"
  fi
}

check_ui_assets() {
  local -a missing=()
  local f
  for f in ui/dist/index.html ui/dist/theme.js ui/dist/app.js ui/dist/app.css; do
    [[ -s "$f" ]] || missing+=("$f")
  done
  if (( ${#missing[@]} > 0 )); then
    record_fail "UI_ASSET: missing or empty ${missing[*]}"
    return
  fi
  if ! grep -qF 'include_str!("../../../ui/dist/index.html")' crates/fnscope-server/src/lib.rs ||
     ! grep -qF 'include_str!("../../../ui/dist/theme.js")' crates/fnscope-server/src/lib.rs ||
     ! grep -qF 'include_str!("../../../ui/dist/app.js")' crates/fnscope-server/src/lib.rs ||
     ! grep -qF 'include_str!("../../../ui/dist/app.css")' crates/fnscope-server/src/lib.rs; then
    record_fail "UI_ASSET: server does not embed all four ui/dist assets"
    return
  fi
  record_pass "UI_ASSET: four embedded assets present and referenced"
}

check_local_verify_gate() {
  local hook='.githooks/pre-push' script='scripts/verify-local.sh' installer='scripts/install-git-hooks.sh'
  local -a missing=()
  [[ -x "$hook" ]] || missing+=("$hook (executable)")
  [[ -x "$script" ]] || missing+=("$script (executable)")
  [[ -x "$installer" ]] || missing+=("$installer (executable)")
  if (( ${#missing[@]} > 0 )); then
    record_fail "LOCAL_VERIFY: missing ${missing[*]}"
    return
  fi
  if ! grep -qF 'fnscope-local-verify' "$hook" || ! grep -qF 'PUSH BLOCKED' "$hook"; then
    record_fail "LOCAL_VERIFY: pre-push hook does not enforce the verification stamp"
    return
  fi
  if ! grep -qF 'LOCAL_VERIFY_OK' "$script" || ! grep -qF 'cargo test --workspace' "$script"; then
    record_fail "LOCAL_VERIFY: verify-local.sh does not run the full local CI replica"
    return
  fi
  if ! grep -qF 'Local verification before every push' AGENTS.md; then
    record_fail "LOCAL_VERIFY: AGENTS.md is missing the local verification rule"
    return
  fi
  record_pass "LOCAL_VERIFY: pre-push hook blocks pushes without a matching HEAD verification stamp"
}

check_scratch_files() {
  local -a offenders=()
  local f rel
  while IFS= read -r -d '' f; do
    rel="${f#"$REPO_ROOT"/}"
    case "$rel" in
      *fnscope-node-*|*fnscope-invoke-*|*.log) offenders+=("$rel") ;;
    esac
  done < <(list_repo_files)
  if (( ${#offenders[@]} > 0 )); then
    record_fail "SCRATCH: untracked scratch/log files: ${offenders[*]}"
  else
    record_pass "SCRATCH: no fnscope-node-*, fnscope-invoke-* or *.log files in repo"
  fi
}

# Feature code roots scanned by ORIGIN_GATE. scripts/, docs/ and tests/ are
# deliberately absent: they carry no product feature code.
ORIGIN_CODE_PATHS=(crates/ ui/src/)

# ORIGIN_GATE allow-list: code-path=pack-slug. The six base crates and ui/src
# shipped under delegated jobs J01..J11; their pack predates the <slug> file
# naming convention, so they map to fnscope-base. An unlisted crate must have
# a pack named after its own directory.
ORIGIN_PATH_PACKS=(
  crates/fnscope-cli=fnscope-base
  crates/fnscope-core=fnscope-base
  crates/fnscope-enrich=fnscope-base
  crates/fnscope-model=fnscope-base
  crates/fnscope-parser=fnscope-base
  crates/fnscope-server=fnscope-base
  crates/fnscope-store=system-store
  crates/fnscope-daemon=persistent-service
  crates/fnscope-cli/src/launch.rs=open-stored
  crates/fnscope-cli/src/source.rs=github-source
  crates/fnscope-server/src/assistant.rs=assistant
  crates/fnscope-server/src/ai_settings.rs=ai-settings
  crates/fnscope-server/src/voice.rs=voice-adapter
  crates/fnscope-server/src/lib.rs=assistant
  crates/fnscope-server/src/runner=unified-runners
  crates/fnscope-server/src/runner.rs=unified-runners
  crates/fnscope-server/src/workspace.rs=workspace-ui
  crates/fnscope-server/src/scope.rs=workspace-ui
  ui/src/main.tsx=workspace-ui
  ui/src/App.tsx=workspace-ui
  ui/src/api.ts=workspace-ui
  ui/src/types.ts=workspace-ui
  ui/src/input.css=workspace-ui
  ui/src/theme.css=workspace-ui
  ui/src/lib=workspace-ui
  ui/src/state=workspace-ui
  ui/src/components=workspace-ui
  ui/src/explorer=workspace-ui
  ui/src/views=workspace-ui
  ui/src/terminal=terminal-output
  ui/src/invoke=workspace-ui
  ui/src/styles=workspace-ui
  ui/src/assistant=assistant
  ui/src/watchers=watcher-orchestration
  ui/src/ai=ai-settings
  ui/src/actions=action-bus
  ui/src/vision=vision-hook
  ui/src/voice=voice-adapter
  ui/src=fnscope-base
)

# Resolve a changed code path to its pack slug from the documented mapping.
origin_pack_slug() {
  local path="$1" entry
  for entry in "${ORIGIN_PATH_PACKS[@]}"; do
    if [[ "$entry" == "$path="* ]]; then
      printf '%s\n' "${entry#*=}"
      return 0
    fi
  done
  printf '%s\n' "${path##*/}"
}

# Short display name: bare crate name for crates/, full key for ui/src.
origin_display_path() {
  printf '%s\n' "${1#crates/}"
}

# Code paths touched by committed, staged, unstaged or untracked changes. Each
# changed file collapses to its owning feature path, so one path yields one
# origin check. No other tree (scripts/, docs/, tests/) is feature code.
changed_code_paths() {
  {
    git diff --name-only main...HEAD -- "${ORIGIN_CODE_PATHS[@]}"
    git diff --cached --name-only -- "${ORIGIN_CODE_PATHS[@]}"
    git diff --name-only -- "${ORIGIN_CODE_PATHS[@]}"
    git ls-files --others --exclude-standard -- "${ORIGIN_CODE_PATHS[@]}"
  } | awk -F/ '
    $1 == "crates" && NF >= 3 {
      if ($2 == "fnscope-server" && $3 == "src" && NF >= 4 &&
          ($4 == "workspace.rs" || $4 == "scope.rs" ||
           $4 == "assistant.rs" || $4 == "ai_settings.rs" ||
           $4 == "voice.rs" ||
           $4 == "lib.rs" || $4 == "runner.rs" || $4 == "runner")) {
        print "crates/fnscope-server/src/" $4;
      } else if ($2 == "fnscope-cli" && $3 == "src" && NF >= 4 && $4 == "launch.rs") {
        print "crates/fnscope-cli/src/launch.rs";
      } else if ($2 == "fnscope-cli" && $3 == "src" && NF >= 4 && $4 == "source.rs") {
        print "crates/fnscope-cli/src/source.rs";
      } else {
        print "crates/" $2;
      }
      next;
    }
    $1 == "ui" && $2 == "src" {
      if ($3 == "lib" || $3 == "state" || $3 == "components" ||
          $3 == "explorer" || $3 == "views" || $3 == "invoke" ||
          $3 == "styles" || $3 == "assistant" || $3 == "watchers" ||
          $3 == "actions" || $3 == "vision" || $3 == "voice") {
        print "ui/src/" $3;
      } else if ($3 == "main.tsx" || $3 == "App.tsx" || $3 == "api.ts" ||
                 $3 == "types.ts" || $3 == "input.css" || $3 == "theme.css") {
        print "ui/src/" $3;
      } else {
        print "ui/src";
      }
    }
  ' | sort -u
}

# A pack is complete only when all three origin documents exist at their real
# paths: <kind>.<ext> (historical base pack) or <kind>-<slug>.<ext>. There is no
# existence-only waiver: DECISION_RECORD checks the content of every GRILL.
pack_has_origin_docs() {
  local slug="$1" kind ext
  local dir="docs/features/$slug"
  for kind in GRILL PRD-TRD IMPL; do
    case "$kind" in
      GRILL) ext=txt ;;
      *) ext=md ;;
    esac
    if [[ -f "$dir/$kind.$ext" || -f "$dir/$kind-$slug.$ext" ]]; then continue; fi
    return 1
  done
  return 0
}

check_origin_gate() {
  local -a paths=()
  local path slug display
  if ! git rev-parse --verify -q main >/dev/null; then
    record_fail 'ORIGIN_GATE: cannot resolve main ref for origin comparison'
    return
  fi
  mapfile -t paths < <(changed_code_paths)
  # Always name the scanned roots and the hit count, including the zero case,
  # so a vacuous PASS cannot masquerade as a real scan.
  record_pass "ORIGIN_GATE: scanned ${ORIGIN_CODE_PATHS[*]}; ${#paths[@]} changed path(s) relative to main"
  for path in "${paths[@]}"; do
    slug="$(origin_pack_slug "$path")"
    display="$(origin_display_path "$path")"
    if pack_has_origin_docs "$slug"; then
      record_pass "ORIGIN_GATE: $display -> docs/features/$slug has GRILL/PRD-TRD/IMPL"
    else
      record_fail "ORIGIN_GATE: $display has no feature pack docs/features/$slug (need GRILL-$slug.txt, PRD-TRD-$slug.md, IMPL-$slug.md)"
    fi
  done
}

# WHY/SOURCE may be bare headings (base pack) or labelled "WHY:" lines.
has_reason_heading() {
  local file="$1" label="$2"
  grep -qE "^[[:space:]]*(${label})[[:space:]]*:?([[:space:]]|$)" "$file"
}

# A locked GRILL file must carry Status: Locked plus either an agent decision
# backed by WHY and SOURCE, or the standard Q/A/Why/Source form.
decision_record_valid() {
  local file="$1"
  grep -qF 'Status: Locked' "$file" || return 1
  if grep -qF '[agent decision]' "$file" \
    && has_reason_heading "$file" 'WHY|Why' \
    && has_reason_heading "$file" 'SOURCE|Source'; then
    return 0
  fi
  if grep -qE '^[[:space:]]*(Q|Question):' "$file" \
    && grep -qE '^[[:space:]]*(A|Answer):' "$file" \
    && grep -qE '^[[:space:]]*(WHY|Why)[[:space:]]*:' "$file" \
    && grep -qE '^[[:space:]]*(SOURCE|Source)[[:space:]]*:' "$file"; then
    return 0
  fi
  return 1
}

check_decision_record() {
  local -a files=()
  local f
  if [[ ! -d docs/features ]]; then
    record_fail 'DECISION_RECORD: docs/features is missing'
    return
  fi
  # GRILL*.txt matches both the legacy base GRILL.txt and GRILL-<slug>.txt.
  mapfile -t files < <(find docs/features -mindepth 2 -maxdepth 2 -type f -name 'GRILL*.txt' | sort)
  if (( ${#files[@]} == 0 )); then
    record_pass 'DECISION_RECORD: no GRILL*.txt packs to check'
    return
  fi
  for f in "${files[@]}"; do
    if decision_record_valid "$f"; then
      record_pass "DECISION_RECORD: $f has Status: Locked and a backed decision"
    else
      record_fail "DECISION_RECORD: $f needs Status: Locked and [agent decision] with WHY/SOURCE or Q/A/Why/Source"
    fi
  done
}

# Prove the byte-level detector against a known positive and negative before
# anyone trusts CULTURE_OK. Uses the same detect_cr_files as the gate above.
self_test() {
  local crlf_sample lf_sample crlf_count lf_count
  SELFTEST_TMPDIR="$(mktemp -d)"
  trap 'if [[ -n "$SELFTEST_TMPDIR" ]]; then rm -rf "$SELFTEST_TMPDIR"; fi' EXIT
  crlf_sample="$SELFTEST_TMPDIR/crlf-sample.txt"
  lf_sample="$SELFTEST_TMPDIR/lf-sample.txt"

  printf 'alpha\r\nbeta\r\n' > "$crlf_sample"
  printf 'alpha\nbeta\n' > "$lf_sample"

  crlf_count="$(tr -cd '\r' < "$crlf_sample" | wc -c)"
  lf_count="$(tr -cd '\r' < "$lf_sample" | wc -c)"
  if (( crlf_count == 0 || lf_count != 0 )); then
    printf 'CULTURE_SELFTEST_FAIL: samples wrong (CRLF CR=%s, LF CR=%s)\n' \
      "$crlf_count" "$lf_count" >&2
    exit 1
  fi

  if [[ -z "$(detect_cr_files "$crlf_sample")" ]]; then
    printf 'CULTURE_SELFTEST_FAIL: known CRLF sample was not detected\n' >&2
    exit 1
  fi
  if [[ -n "$(detect_cr_files "$lf_sample")" ]]; then
    printf 'CULTURE_SELFTEST_FAIL: known LF sample was reported as CRLF\n' >&2
    exit 1
  fi

  local mapped
  mapped="$(origin_pack_slug 'ui/src')"
  if [[ "$mapped" != 'fnscope-base' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: ui/src mapped to %s, expected fnscope-base\n' "$mapped" >&2
    exit 1
  fi
  mapped="$(origin_pack_slug 'ui/src/lib')"
  if [[ "$mapped" != 'workspace-ui' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: ui/src/lib mapped to %s, expected workspace-ui\n' "$mapped" >&2
    exit 1
  fi
  mapped="$(origin_pack_slug 'crates/fnscope-server')"
  if [[ "$mapped" != 'fnscope-base' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: server crate mapped to %s, expected fnscope-base\n' "$mapped" >&2
    exit 1
  fi
  mapped="$(origin_pack_slug 'crates/fnscope-server/src/workspace.rs')"
  if [[ "$mapped" != 'workspace-ui' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: workspace.rs mapped to %s, expected workspace-ui\n' "$mapped" >&2
    exit 1
  fi
  mapped="$(origin_pack_slug 'crates/fnscope-server/src/assistant.rs')"
  if [[ "$mapped" != 'assistant' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: assistant.rs mapped to %s, expected assistant\n' "$mapped" >&2
    exit 1
  fi
  mapped="$(origin_pack_slug 'ui/src/assistant')"
  if [[ "$mapped" != 'assistant' ]]; then
    printf 'CULTURE_SELFTEST_FAIL: ui/src/assistant mapped to %s, expected assistant\n' "$mapped" >&2
    exit 1
  fi

  # Clean up before the marker so no post-marker error can follow a green.
  rm -rf "$SELFTEST_TMPDIR"
  SELFTEST_TMPDIR=''
  trap - EXIT
  printf 'CULTURE_SELFTEST_OK\n'
}

if [[ "${1:-}" == '--self-test' ]]; then
  self_test
  exit 0
fi
if (( $# > 0 )); then
  printf 'Usage: %s [--self-test]\n' "$0" >&2
  exit 2
fi

check_crlf
check_absolute_paths
check_process_patterns
check_drift
check_doc_headings
check_contract_symbols
check_ui_assets
check_local_verify_gate
check_scratch_files
check_origin_gate
check_decision_record

if (( ${#FAILURES[@]} > 0 )); then
  reason="$(printf '%s; ' "${FAILURES[@]}")"
  printf 'CULTURE_FAIL: %s\n' "${reason%; }"
  exit 1
fi
printf 'CULTURE_OK\n'
