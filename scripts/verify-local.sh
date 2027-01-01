#!/usr/bin/env bash
# Runs the full CI Verify job locally and stamps the exact HEAD tree for pre-push.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

step() { printf '\n== %s ==\n' "$1"; }

if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "LOCAL_VERIFY_FAIL: tracked changes are uncommitted." >&2
  echo "Commit first, then run bash scripts/verify-local.sh so the stamp matches HEAD." >&2
  exit 1
fi

GIT_DIR="$(git rev-parse --absolute-git-dir)"
STAMP="$GIT_DIR/fnscope-local-verify"
rm -f "$STAMP"
bash "$ROOT/scripts/install-git-hooks.sh"

step "Install UI dependencies if needed"
if [[ ! -d ui/node_modules ]]; then
  npm ci --prefix ui
fi

step "Rebuild the embedded UI"
bash ui/build.sh

step "Verify committed UI artifacts"
git diff --exit-code -- ui/dist

step "UI checks"
node ui/scripts/check-ui.mjs
node ui/scripts/check-ui.mjs --self-test
npm --prefix ui test

step "Rust format"
cargo fmt --all -- --check
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check

step "Workspace tests"
cargo test --workspace

step "Culture gate"
bash scripts/check-culture.sh --self-test
bash scripts/check-culture.sh

step "Modularity gate"
MODULARITY_BASE_REF="${MODULARITY_BASE_REF:-main}" bash scripts/check-modularity.sh --self-test
MODULARITY_BASE_REF="${MODULARITY_BASE_REF:-main}" bash scripts/check-modularity.sh

step "Release notes and changelog format"
bash scripts/check-release-notes.sh --all
bash scripts/check-changelog.sh --all

step "Desktop ACL"
node scripts/check-desktop-acl.mjs

if git diff --name-only main...HEAD -- apps/desktop/src-tauri | grep -q .; then
  step "Tauri crate check"
  # WSL Debian may lack the WebKitGTK/JavaScriptCore pkg-config files that the
  # Linux desktop deps need. When the Windows GNU target is installed, compile
  # the same desktop crate for that target instead of skipping the check.
  if pkg-config --exists javascriptcoregtk-4.1 2>/dev/null; then
    cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
  elif rustup target list --installed 2>/dev/null | grep -qx 'x86_64-pc-windows-gnu'; then
    echo "host WebKitGTK pkg-config unavailable; checking desktop crate for x86_64-pc-windows-gnu"
    cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --target x86_64-pc-windows-gnu
  else
    cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
  fi
fi

TREE="$(git rev-parse 'HEAD^{tree}')"
HEAD_SHA="$(git rev-parse HEAD)"
{
  printf 'tree %s\n' "$TREE"
  printf 'head %s\n' "$HEAD_SHA"
  printf 'verified_at %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
} > "$STAMP"
printf '\nLOCAL_VERIFY_OK tree=%s head=%s\n' "$TREE" "$HEAD_SHA"
