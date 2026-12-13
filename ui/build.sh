#!/usr/bin/env bash
# Produce the static assets the Rust server embeds with include_str!.
# Everything here is build-time only; the runtime stays Rust-only.

# Fail fast: a half-written dist/ asset would silently ship a broken UI.
set -euo pipefail

# Resolve this script's own directory so the build works from WSL, from
# PowerShell via `wsl.exe -d Debian --exec bash .../ui/build.sh`, or from any
# working directory. No drive letters or user paths are hardcoded.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

# The source fingerprint is shared with the surface gate so a stamped bundle can
# be compared against the tree that produced it.
# shellcheck source=../scripts/ui-source-hash.sh
source "$SCRIPT_DIR/../scripts/ui-source-hash.sh"

# dist/ holds the committed artifacts; recreate it if a checkout lacks it.
mkdir -p dist

# Dependencies are needed only to produce dist/. Install once when absent.
if [ ! -d node_modules ]; then
  npm install --no-audit --no-fund
fi

# Keep the served HTML in sync with the source template.
cp index.html dist/index.html

# Stamp the copy (never the template) with the fingerprint of the sources that
# produced it. crates/fnscope-server embeds this file, so the same stamp ends up
# inside the CLI and the Tauri app and any surface can be checked for staleness.
UI_BUILD_STAMP="$(fnscope_ui_source_hash "$SCRIPT_DIR/..")"
sed "s|<meta name=\"fnscope-build\" content=\"dev\" />|<meta name=\"fnscope-build\" content=\"$UI_BUILD_STAMP\" />|" \
  dist/index.html > dist/index.html.tmp
mv dist/index.html.tmp dist/index.html

# Pre-paint palette bootstrap; external so the strict CSP needs no inline hash.
cp src/theme.js dist/theme.js

# Tailwind scans src/**/*.{ts,tsx} and emits a minified stylesheet containing
# only the utility classes the explorer actually uses.
./node_modules/.bin/tailwindcss -i ./src/input.css -o ./dist/app.css --minify

# xterm ships its own structural CSS. The project has no PostCSS node_modules
# import pipeline, so append it to the one stylesheet the server embeds. This
# must happen after Tailwind and before esbuild (which only writes app.js).
cat ./node_modules/@xterm/xterm/css/xterm.css >> ./dist/app.css

# esbuild bundles React, ReactDOM, lucide-react and the explorer into one ESM
# file that the browser loads directly from the Rust server.
./node_modules/.bin/esbuild src/main.tsx \
  --bundle \
  --minify \
  --format=esm \
  --jsx=automatic \
  --define:process.env.NODE_ENV='"production"' \
  --outfile=dist/app.js

# Report exact sizes so CI (and the orchestrator) can assert real bundles.
wc -c dist/index.html dist/theme.js dist/app.js dist/app.css
