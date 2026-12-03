#!/usr/bin/env bash
# Prove bare `fnscope` serves every stored project without scanning a directory.
# Usage: bash scripts/open-stored-smoke.sh [port]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=repo-root.sh
source "$SCRIPT_DIR/repo-root.sh"

PORT="${1:-4313}"
BASE="http://127.0.0.1:${PORT}"
TMP_DIR="$(mktemp -d /tmp/fnscope-open-stored-XXXXXX)"
PIDFILE="$TMP_DIR/server.pid"
LOGFILE="$TMP_DIR/server.log"
BIN="${FNSCOPE_BIN:-$REPO_ROOT/target/release/fnscope}"

cd "$REPO_ROOT"

stop_server() {
  local pid="" i=0
  if [[ -f "$PIDFILE" ]]; then
    pid="$(cat "$PIDFILE" 2>/dev/null || true)"
  fi
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid" 2>/dev/null || true
    while kill -0 "$pid" 2>/dev/null && [[ "$i" -lt 20 ]]; do
      sleep 0.1
      i=$((i + 1))
    done
    kill -9 "$pid" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR"
}

trap stop_server EXIT

if [[ ! -x "$BIN" ]]; then
  echo "open-stored-smoke: missing $BIN; build the release binary first" >&2
  exit 1
fi

"$BIN" scan "$REPO_ROOT/tests/fixtures/workspace/alpha" --db "$TMP_DIR/fnscope.db" >/dev/null
"$BIN" scan "$REPO_ROOT/tests/fixtures/workspace/beta" --db "$TMP_DIR/fnscope.db" >/dev/null

echo "[open-stored] starting bare fnscope open on $BASE (log: $LOGFILE)"
FNSCOPE_NO_OPEN=1 "$BIN" --port "$PORT" --no-watch --db "$TMP_DIR/fnscope.db" \
  >"$LOGFILE" 2>&1 &
echo $! >"$PIDFILE"

ready=0
for ((attempt = 1; attempt <= 80; attempt++)); do
  if curl -fsS --max-time 2 "$BASE/api/health" >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 0.25
done
if [[ "$ready" -ne 1 ]]; then
  echo "open-stored-smoke: server did not become healthy" >&2
  tail -n 40 "$LOGFILE" >&2 || true
  exit 1
fi

curl -fsS --max-time 5 "$BASE/api/scopes" -o "$TMP_DIR/scopes.json"
node --input-type=commonjs -e '
const fs = require("node:fs");
const list = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const problems = [];
if (!Array.isArray(list.scopes) || list.scopes.length !== 2) {
  problems.push("expected two stored scopes");
}
for (const scope of list.scopes || []) {
  if (!/^project-[0-9]+$/.test(scope.id)) problems.push("bad scope id: " + scope.id);
  if (scope.available !== true) problems.push("scope unavailable: " + scope.id);
  if (!scope.rootDir || scope.rootDir.includes(":")) {
    problems.push("scope root is not relative: " + scope.id);
  }
}
if (!list.scopes?.some((scope) => scope.id === list.defaultScope)) {
  problems.push("default scope is not in the list");
}
if (problems.length > 0) {
  for (const problem of problems) console.error("OPEN_STORED_FAIL: " + problem);
  process.exit(1);
}
' "$TMP_DIR/scopes.json"

for SCOPE in project-1 project-2; do
  curl -fsS --max-time 5 "$BASE/api/scopes/$SCOPE/fn-graph.json" -o "$TMP_DIR/$SCOPE.json"
  node --input-type=commonjs -e '
const fs = require("node:fs");
const graph = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
if (graph.tool !== "fnscope" || !Array.isArray(graph.functions) || graph.functions.length === 0) {
  console.error("OPEN_STORED_FAIL: scope graph is not a fnscope graph");
  process.exit(1);
}
' "$TMP_DIR/$SCOPE.json"
done

# An empty store must fail clearly and must not fall back to scanning the cwd.
if FNSCOPE_NO_OPEN=1 "$BIN" --port "$((PORT + 1))" --no-watch --db "$TMP_DIR/empty.db" \
  >"$TMP_DIR/empty.log" 2>&1; then
  echo "open-stored-smoke: empty store unexpectedly started a server" >&2
  exit 1
fi
grep -q "no stored projects yet" "$TMP_DIR/empty.log"

stop_server
trap - EXIT
echo "OPEN_STORED_SMOKE_OK"
