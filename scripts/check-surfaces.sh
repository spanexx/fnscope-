#!/usr/bin/env bash
# Surface gate: proves the browser bundle, the WSL CLI, the Windows CLI and the
# installed Tauri desktop app all embed the same UI source fingerprint as this
# tree. Prints one PASS/SKIP/FAIL line per surface, then SURFACES_OK or
# SURFACES_STALE: <reason>. No build, no network, no service start, no waits.
# Run: bash scripts/check-surfaces.sh
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=repo-root.sh
source "$SCRIPT_DIR/repo-root.sh"
# shellcheck source=ui-source-hash.sh
source "$SCRIPT_DIR/ui-source-hash.sh"
cd "$REPO_ROOT"

FAILURES=()
record_pass() { printf '[PASS] %s\n' "$1"; }
record_skip() { printf '[SKIP] %s\n' "$1"; }
record_fail() { FAILURES+=("$1"); printf '[FAIL] %s\n' "$1"; }

# One fingerprint for the whole gate: the UI inputs that the server embeds.
EXPECTED="$(fnscope_ui_source_hash "$REPO_ROOT")"

# Compares the stamp inside $2 (HTML file or binary) with the expected hash.
# $1 names the surface in the message.
check_stamp() {
  local surface="$1" path="$2" stamp
  stamp="$(fnscope_embedded_ui_stamp "$path")"
  if [[ -z "$stamp" ]]; then
    record_fail "$surface: $path carries no build stamp (built before the stamp existed); rebuild it"
  elif [[ "$stamp" != "$EXPECTED" ]]; then
    record_fail "$surface: $path was built from UI sources $stamp, this tree is $EXPECTED; rebuild it"
  else
    record_pass "$surface: $path matches UI sources $EXPECTED"
  fi
}

# The desktop installer lives under the Windows LOCALAPPDATA of whichever user
# runs the gate. Resolve it through interop so no user path is committed.
resolve_desktop_bin() {
  if [[ -n "${FNSCOPE_DESKTOP_BIN:-}" ]]; then
    printf '%s\n' "$FNSCOPE_DESKTOP_BIN"
    return 0
  fi
  command -v powershell.exe >/dev/null 2>&1 || return 1
  local local_appdata
  local_appdata="$(powershell.exe -NoProfile -Command '$env:LOCALAPPDATA' 2>/dev/null | tr -d '\r' || true)"
  [[ -n "$local_appdata" ]] || return 1
  wslpath -u "${local_appdata}\\fnscope\\fnscope-desktop.exe" 2>/dev/null || return 1
}

# The user's Windows `fnscope` command is a separate install from the WSL one.
resolve_windows_cli() {
  if [[ -n "${FNSCOPE_WINDOWS_CLI:-}" ]]; then
    printf '%s\n' "$FNSCOPE_WINDOWS_CLI"
    return 0
  fi
  command -v powershell.exe >/dev/null 2>&1 || return 1
  local profile
  profile="$(powershell.exe -NoProfile -Command '$env:USERPROFILE' 2>/dev/null | tr -d '\r' || true)"
  [[ -n "$profile" ]] || return 1
  wslpath -u "${profile}\\.local\\bin\\fnscope.exe" 2>/dev/null || return 1
}

# Surface 1: the browser bundle the server serves from ui/dist.
if [[ ! -f ui/dist/index.html ]]; then
  record_fail "browser bundle: ui/dist/index.html is missing; run bash ui/build.sh"
else
  check_stamp "browser bundle" ui/dist/index.html
fi

# Surface 2: the CLI first on PATH, or the usual per-user install locations when
# a non-login shell has a short PATH.
cli_bin="$(command -v fnscope || true)"
if [[ -z "$cli_bin" ]]; then
  for candidate in "$HOME/.local/bin/fnscope" "$HOME/.cargo/bin/fnscope"; do
    if [[ -x "$candidate" ]]; then cli_bin="$candidate"; break; fi
  done
fi
if [[ -z "$cli_bin" ]]; then
  record_fail "wsl cli: no fnscope on PATH or in the per-user bin directories; install it from crates/fnscope-cli"
elif [[ ! -f "$cli_bin" ]]; then
  record_skip "wsl cli: $cli_bin is not a local file (shim)"
else
  check_stamp "wsl cli" "$cli_bin"
fi

# Surface 3: the user-facing Windows CLI, a separate install from the WSL one.
windows_cli="$(resolve_windows_cli || true)"
if [[ -z "$windows_cli" ]]; then
  record_skip "windows cli: no fnscope.exe in the Windows profile (set FNSCOPE_WINDOWS_CLI or run scripts/install-windows-cli.sh)"
elif [[ ! -f "$windows_cli" ]]; then
  record_skip "windows cli: $windows_cli is not installed; run scripts/install-windows-cli.sh <built-fnscope.exe>"
else
  check_stamp "windows cli" "$windows_cli"
fi

# Surface 4: the installed Tauri desktop app, the surface the user actually
# runs. A stale binary here is a hard failure even when the browser tab is
# current, which is exactly the bug this gate exists to prevent.
desktop_bin="$(resolve_desktop_bin || true)"
if [[ -z "$desktop_bin" ]]; then
  record_skip "tauri desktop: no installed app found; set FNSCOPE_DESKTOP_BIN to check one"
elif [[ ! -f "$desktop_bin" ]]; then
  record_fail "tauri desktop: $desktop_bin does not exist"
else
  check_stamp "tauri desktop" "$desktop_bin"
fi

if (( ${#FAILURES[@]} > 0 )); then
  printf 'SURFACES_STALE: %s\n' "${FAILURES[*]}"
  exit 1
fi
printf 'SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources %s\n' "$EXPECTED"
