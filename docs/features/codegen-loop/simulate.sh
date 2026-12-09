#!/usr/bin/env bash
# Canonical simulation for codegen-loop (Feature 6).
#
# Seeds a TypeScript blueprint, proves the dry-run plan and markers, applies and
# scans, re-applies (unchanged), blocks an unmarked file then overwrites it, and
# exercises HTTP, MCP and the embedded UI markers. Leaves no process behind.
set -euo pipefail

export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-codegen-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
SERVER_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "CODEGEN_SIM_FAIL: $*"; exit 1; }

cleanup() {
  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

json_string() {
  local key="$1" file="$2"
  sed -n "s/.*\"$key\"[[:space:]]*:[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" "$file" | head -n 1
}

cargo build -p fnscope --bin fnscope >/dev/null

say "== 1. seed a TypeScript project with a schema and a draft =="
"$BIN" create --path "$APP" --name app --language TypeScript --database postgres --db "$DB" --json >"$TMP/create.json"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "create returned no scopeId"
cat >"$TMP/user.json" <<'EOF'
{"id":"sch_user","name":"User","fields":[{"id":"fld_id","name":"id","fieldType":"uuid","required":true}],"relations":[]}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/user.json" --db "$DB" --json >/dev/null
cat >"$TMP/draft.json" <<'EOF'
{"kind":"controller","name":"POST /checkout","module":"CheckoutModule",
 "inputs":[{"name":"amount","fieldType":"number","required":true}],
 "steps":[{"title":"load the wallet"},{"title":"charge the wallet"}],
 "returns":"Receipt","errors":["InsufficientFundsError"],
 "edges":[{"targetSchemaId":"sch_user","kind":"mutates","label":"wallet"}]}
EOF
"$BIN" draft create --path "$APP" --draft @"$TMP/draft.json" --db "$DB" --json >"$TMP/draft-created.json"
FN_ID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["draft"]["id"])' "$TMP/draft-created.json")"
[[ -n "$FN_ID" ]] || fail "draft create returned no id"

say "== 2. a dry run plans files and writes nothing =="
"$BIN" generate --path "$APP" --dry-run --db "$DB" --json >"$TMP/plan.json"
grep -q '"action"[[:space:]]*:[[:space:]]*"created"' "$TMP/plan.json" || fail "plan has no created file"
grep -q 'src/checkout-module/post-checkout.ts' "$TMP/plan.json" || { say '--- plan'; cat "$TMP/plan.json"; fail "draft file missing from the plan"; }
grep -q "\"fnId\"[[:space:]]*:[[:space:]]*\"$FN_ID\"" "$TMP/plan.json" || fail "plan has no link for the draft"
[[ ! -d "$APP/src" ]] || fail "dry run wrote files"

say "== 3. apply writes marked files and auto-scans =="
"$BIN" generate --path "$APP" --db "$DB" --json >"$TMP/applied.json"
grep -q '"applied"[[:space:]]*:[[:space:]]*true' "$TMP/applied.json" || fail "apply did not report applied"
FILE="$APP/src/checkout-module/post-checkout.ts"
[[ -f "$FILE" ]] || fail "draft file was not written"
grep -q 'fnscope:generated' "$FILE" || fail "generated marker missing"
grep -q "fnscope:fn=$FN_ID" "$FILE" || fail "stable fn id missing"
grep -q 'export function' "$FILE" || fail "generated function missing"
grep -q 'User' "$APP/src/models.ts" || fail "schema model file missing"

say "== 4. a second apply is unchanged =="
"$BIN" generate --path "$APP" --db "$DB" --json >"$TMP/second.json"
grep -q '"action"[[:space:]]*:[[:space:]]*"unchanged"' "$TMP/second.json" || fail "second apply is not unchanged"

say "== 5. an unmarked file is blocked, then overwrite updates it =="
printf 'hand written\n' >"$FILE"
"$BIN" generate --path "$APP" --db "$DB" --json >"$TMP/blocked.json"
grep -q '"action"[[:space:]]*:[[:space:]]*"blocked"' "$TMP/blocked.json" || fail "unmarked file was not blocked"
[[ "$(cat "$FILE")" == "hand written" ]] || fail "blocked apply overwrote the file"
"$BIN" generate --path "$APP" --overwrite --db "$DB" --json >"$TMP/overwritten.json"
grep -q '"action"[[:space:]]*:[[:space:]]*"updated"' "$TMP/overwritten.json" || fail "overwrite did not update"
grep -q 'fnscope:generated' "$FILE" || fail "overwrite lost the marker"

say "== 6. HTTP dry run and apply =="
"$BIN" open --db "$DB" --port 0 --no-watch >"$TMP/open.out" 2>"$TMP/open.err" &
SERVER_PID=$!
URL=""
for _ in $(seq 1 100); do
  URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/open.out" "$TMP/open.err" | head -n 1)"
  [[ -n "$URL" ]] && break
  sleep 0.1
done
[[ -n "$URL" ]] || fail "server did not print its URL"
CODE="$(curl -s -o "$TMP/http-dry.json" -w '%{http_code}' -X POST -H 'content-type: application/json' \
  -d '{"dryRun":true}' "$URL/api/scopes/$SCOPE_ID/generate")"
[[ "$CODE" == "200" ]] || fail "dry-run route returned $CODE"
grep -q '"files"' "$TMP/http-dry.json" || fail "dry-run body has no files"
CODE="$(curl -s -o "$TMP/http-apply.json" -w '%{http_code}' -X POST -H 'content-type: application/json' \
  -d '{"dryRun":false,"overwrite":true}' "$URL/api/scopes/$SCOPE_ID/generate")"
[[ "$CODE" == "200" ]] || fail "apply route returned $CODE"
curl -fsS "$URL/api/scopes/$SCOPE_ID/fn-graph.json" >"$TMP/graph.json"
grep -qi 'checkout' "$TMP/graph.json" || fail "auto-scan did not pick up the generated function"
MISSING="$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' \
  -d '{"dryRun":true}' "$URL/api/scopes/not-a-scope/generate")"
[[ "$MISSING" == "404" ]] || fail "unknown scope returned $MISSING"

say "== 7. MCP generate_code returns a plan =="
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"generate_code\",\"arguments\":{\"scopeId\":\"$SCOPE_ID\",\"dryRun\":true}}}" \
  | "$BIN" mcp --db "$DB" >"$TMP/mcp.out" 2>"$TMP/mcp.err" || fail "MCP exited non-zero"
grep -q 'checkout' "$TMP/mcp.out" || fail "MCP plan missed the generated file"

say "== 8. an empty project generates no files =="
EMPTY="$TMP/empty"
"$BIN" create --path "$EMPTY" --name empty --language Rust --db "$TMP/empty.db" --json >/dev/null
"$BIN" generate --path "$EMPTY" --dry-run --db "$TMP/empty.db" --json >"$TMP/empty-plan.json"
grep -q '"files"[[:space:]]*:[[:space:]]*\[\]' "$TMP/empty-plan.json" || fail "empty blueprint generated files"

say "== 9. the embedded UI carries the generate flow =="
curl -fsS "$URL/app.js" >"$TMP/app.js"
grep -q 'Generate Code' "$TMP/app.js" || fail "app.js has no Generate Code action"
grep -q 'data-generate-dialog' "$TMP/app.js" || fail "app.js has no plan dialog"
grep -q 'data-generated' "$TMP/app.js" || fail "app.js has no GENERATED chip"
grep -q '/generate' "$TMP/app.js" || fail "app.js has no generate route call"

say ""
say "CODEGEN_SIM_OK"
say "Browser evidence still required by VERIFY: plan dialog, blocked warning, apply, GENERATED chip."
