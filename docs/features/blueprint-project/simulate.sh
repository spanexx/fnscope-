#!/usr/bin/env bash
# Post-implementation simulation for blueprint-project (Feature 1).
#
# Drives the real CLI, the real HTTP routes and the real MCP stdio loop against a
# temporary database, then prints BLUEPRINT_SIM_OK. It leaves no process, port or
# scratch directory behind.
set -euo pipefail

# Never launch a browser from the simulation.
export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-blueprint-sim.XXXXXX")"
DB="$TMP/fnscope.db"
MCP_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "BLUEPRINT_SIM_FAIL: $*"; exit 1; }

cleanup() {
  if [[ -n "$MCP_PID" ]] && kill -0 "$MCP_PID" 2>/dev/null; then
    kill "$MCP_PID" 2>/dev/null || true
    wait "$MCP_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

json_string() {
  # Extracts the first value for a top-level key from a small JSON object.
  local key="$1" file="$2"
  sed -n "s/.*\"$key\"[[:space:]]*:[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" "$file" | head -n 1
}

# Build incrementally so the simulation always exercises the current tree.
cargo build -p fnscope --bin fnscope >/dev/null

say "== 1. create from the CLI =="
"$BIN" create \
  --path "$TMP/demo" \
  --name demo \
  --language TypeScript \
  --framework NestJS \
  --database "PostgreSQL + Prisma" \
  --notes "orders API" \
  --db "$DB" --json >"$TMP/create.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/create.json" || fail "create did not return ok:true"
grep -q '"language"[[:space:]]*:[[:space:]]*"TypeScript"' "$TMP/create.json" || fail "language missing"
[[ -d "$TMP/demo" ]] || fail "create did not make the folder"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "create did not return a scopeId"
say "   scope=$SCOPE_ID"

say "== 2. environment probe =="
"$BIN" env --json >"$TMP/env.json"
for id in node python go cargo docker; do
  grep -q "\"id\"[[:space:]]*:[[:space:]]*\"$id\"" "$TMP/env.json" || fail "env probe omitted $id"
done
grep -q '"ready"' "$TMP/env.json" || fail "env probe has no ready flags"

say "== 2b. freeform stack values =="
"$BIN" create \
  --path "$TMP/freeform" \
  --name freeform \
  --language Elixir \
  --framework Phoenix \
  --database SurrealDB \
  --db "$DB" --json >"$TMP/freeform.json"
grep -q '"language"[[:space:]]*:[[:space:]]*"Elixir"' "$TMP/freeform.json" || fail "custom language lost"
grep -q '"framework"[[:space:]]*:[[:space:]]*"Phoenix"' "$TMP/freeform.json" || fail "custom framework lost"
grep -q '"database"[[:space:]]*:[[:space:]]*"SurrealDB"' "$TMP/freeform.json" || fail "custom database lost"

say "== 2c. a missing runtime is not a blocker =="
FNSCOPE_CARGO="$TMP/absent/cargo" "$BIN" env --json >"$TMP/env-missing.json"
grep -A6 '"id"[[:space:]]*:[[:space:]]*"cargo"' "$TMP/env-missing.json" | grep -q '"ready"[[:space:]]*:[[:space:]]*false' \
  || fail "cargo override did not report ready:false"
"$BIN" create --path "$TMP/rust-still-works" --name rust-still-works --language Rust --db "$DB" --json \
  >"$TMP/rust-create.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/rust-create.json" || fail "missing cargo blocked creation"

say "== 3. unsafe CLI input =="
if "$BIN" create --path "$TMP/cli-escape" --name "../escape" --language Rust --db "$DB" >/dev/null 2>&1; then
  fail "unsafe name was accepted"
fi
[[ ! -e "$TMP/escape" && ! -e "$TMP/cli-escape/escape" ]] || fail "unsafe name escaped"

say "== 3b. a blueprint survives a real rescan =="
SAMPLE="$TMP/sample_app"
cp -R "$ROOT/tests/fixtures/sample_app" "$SAMPLE"
"$BIN" create --path "$SAMPLE" --name sample --language TypeScript --db "$DB" --json >"$TMP/sample-create.json"
"$BIN" scan "$SAMPLE" --db "$DB" >"$TMP/sample-scan.log" 2>&1 || fail "rescan of the sample app failed"

say "== 4. MCP over stdio + HTTP =="
# A coprocess gives the MCP child a real stdin/stdout pipe; a plain file would not.
coproc MCP { "$BIN" mcp --db "$DB" --port 0 2>"$TMP/mcp.err"; }
MCP_PID=$MCP_PID
exec {MCP_IN}>&"${MCP[1]}"
exec {MCP_OUT}<&"${MCP[0]}"
URL=""
for _ in $(seq 1 100); do
  URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/mcp.err" | head -n 1)"
  [[ -n "$URL" ]] && break
  sleep 0.1
done
[[ -n "$URL" ]] || fail "mcp did not print its bound URL"
say "   ui=$URL"
[[ -f "$TMP/fnscope.db.server.json" ]] || fail "running server did not write server.json"
grep -q '"port"' "$TMP/fnscope.db.server.json" || fail "server.json has no port"
grep -q '"pid"' "$TMP/fnscope.db.server.json" || fail "server.json has no pid"

# A separate CLI process must forward to the running server, not open a second one.
"$BIN" create --path "$TMP/forwarded" --name forwarded --language Go --db "$DB" --json \
  >"$TMP/forward.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/forward.json" || fail "forwarded create failed"
curl -fsS "$URL/api/scopes" >"$TMP/forward-scopes.json"
grep -q '"forwarded"' "$TMP/forward-scopes.json" || fail "active server did not see the forwarded project"

# A tiny line-oriented JSON-RPC client over the child's stdin/stdout.
rpc() {
  local payload="$1"
  printf '%s\n' "$payload" >&"$MCP_IN"
  local line=""
  local tries=0
  while :; do
    IFS= read -r -t 5 line <&"$MCP_OUT" || fail "no MCP response for $payload"
    [[ -n "$line" ]] && break
    tries=$((tries + 1))
    ((tries > 20)) && fail "empty MCP stdout"
  done
  printf '%s\n' "$line"
}

notify() {
  printf '%s\n' "$1" >&"$MCP_IN"
}

RPC_INIT="$(rpc '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sim","version":"1"}}}')"
grep -q '"protocolVersion"' <<<"$RPC_INIT" || fail "initialize has no protocolVersion"
notify '{"jsonrpc":"2.0","method":"notifications/initialized"}'

RPC_TOOLS="$(rpc '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}')"
for tool in create_project get_project_blueprint list_projects probe_environment; do
  grep -q "\"$tool\"" <<<"$RPC_TOOLS" || fail "tools/list omitted $tool"
done

RPC_CREATE="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"create_project\",\"arguments\":{\"path\":\"$TMP/agent\",\"name\":\"agent\",\"language\":\"Python\",\"framework\":\"FastAPI\"}}}")"
grep -q '"isError"[[:space:]]*:[[:space:]]*false' <<<"$RPC_CREATE" || fail "MCP create_project failed: $RPC_CREATE"

RPC_GET="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"get_project_blueprint\",\"arguments\":{\"path\":\"$TMP/agent\"}}}")"
grep -q 'Python' <<<"$RPC_GET" || fail "MCP get_project_blueprint missed the stack: $RPC_GET"

RPC_LIST="$(rpc '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_projects","arguments":{}}}')"
grep -q 'agent' <<<"$RPC_LIST" || fail "MCP list_projects missed the new project"

RPC_PROBE="$(rpc '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"probe_environment","arguments":{}}}')"
grep -q 'runtimes' <<<"$RPC_PROBE" || fail "MCP probe_environment returned no runtimes"

say "== 4b. duplicate create is stable and updates the blueprint =="
"$BIN" create --path "$TMP/demo" --name demo --language TypeScript --framework Fastify \
  --db "$DB" --json >"$TMP/duplicate.json"
DUP_SCOPE="$(json_string scopeId "$TMP/duplicate.json")"
[[ "$DUP_SCOPE" == "$SCOPE_ID" ]] || fail "duplicate create changed the scope id"
RPC_DUP="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"name\":\"get_project_blueprint\",\"arguments\":{\"path\":\"$TMP/demo\"}}}")"
grep -q 'Fastify' <<<"$RPC_DUP" || fail "duplicate create did not update the framework"

say "== 5. HTTP sees MCP's project without a restart =="
curl -fsS "$URL/api/scopes" >"$TMP/scopes.json"
grep -q '"agent"' "$TMP/scopes.json" || fail "HTTP scope list missed the MCP project"
grep -q '"functionCount"[[:space:]]*:[[:space:]]*0' "$TMP/scopes.json" || fail "new scope is not empty"
grep -q '"blueprint"' "$TMP/scopes.json" || fail "scope list has no blueprint"

say "== 5b. the rescanned project kept its blueprint =="
curl -fsS "$URL/api/workspace/blueprint?path=$SAMPLE" >"$TMP/sample-blueprint.json"
grep -q '"sample"' "$TMP/sample-blueprint.json" || fail "blueprint did not survive the rescan"

say "== 6. HTTP create + blueprint route + unsafe path =="
curl -fsS -X POST "$URL/api/workspace/create" \
  -H 'Content-Type: application/json' \
  -d "{\"path\":\"$TMP/http\",\"name\":\"http\",\"language\":\"Go\",\"framework\":\"Gin\"}" \
  >"$TMP/http-create.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/http-create.json" || fail "HTTP create failed"
HTTP_SCOPE="$(json_string scopeId "$TMP/http-create.json")"
[[ -n "$HTTP_SCOPE" ]] || fail "HTTP create returned no scopeId"
curl -fsS "$URL/api/scopes/$HTTP_SCOPE/blueprint" >"$TMP/blueprint.json"
grep -q '"Gin"' "$TMP/blueprint.json" || fail "blueprint route missed the framework"

CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$URL/api/workspace/create" \
  -H 'Content-Type: application/json' \
  -d "{\"path\":\"$TMP/escape\",\"name\":\"../escape\",\"language\":\"Rust\"}")"
[[ "$CODE" == "400" ]] || fail "unsafe HTTP name returned $CODE, expected 400"
[[ ! -e "$TMP/escape" ]] || fail "unsafe HTTP name escaped"

say "== 7. empty store starts a workspace =="
EMPTY_DB="$TMP/empty-store/empty.db"
"$BIN" open --db "$EMPTY_DB" --port 0 --no-watch >"$TMP/open.out" 2>"$TMP/open.err" &
OPEN_PID=$!
OPEN_URL=""
for _ in $(seq 1 100); do
  OPEN_URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/open.err" "$TMP/open.out" | head -n 1)"
  [[ -n "$OPEN_URL" ]] && break
  sleep 0.1
done
[[ -n "$OPEN_URL" ]] || {
  kill "$OPEN_PID" 2>/dev/null || true
  fail "empty store did not print a bound URL"
}
curl -fsS "$OPEN_URL/api/scopes" >"$TMP/empty-scopes.json"
grep -q '"scopes"[[:space:]]*:[[:space:]]*\[\]' "$TMP/empty-scopes.json" || {
  kill "$OPEN_PID" 2>/dev/null || true
  fail "empty store did not serve an empty scope list"
}
kill "$OPEN_PID" 2>/dev/null || true
wait "$OPEN_PID" 2>/dev/null || true

exec {MCP_IN}>&-
eval "exec ${MCP[1]}>&-"
wait "$MCP_PID" 2>/dev/null || true
MCP_PID=""
[[ ! -f "$TMP/fnscope.db.server.json" ]] || fail "server.json survived a graceful MCP shutdown"

say "BLUEPRINT_SIM_OK"
