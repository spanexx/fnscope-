#!/usr/bin/env bash
# Post-implementation simulation for schema-blocks (Feature 3).
#
# Seeds a temporary database through the CLI, starts the real server, and proves
# the schema routes, the empty-function graph and the built UI assets. Browser
# interaction evidence lives in VERIFY-schema-blocks.md. Leaves no process or
# directory behind.
set -euo pipefail

export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-schema-blocks-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
SERVER_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "SCHEMA_BLOCKS_SIM_FAIL: $*"; exit 1; }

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

say "== 1. seed a zero-function project with two schemas =="
"$BIN" create --path "$APP" --name app --language TypeScript --db "$DB" --json >"$TMP/create.json"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "create returned no scopeId"

cat >"$TMP/user.json" <<'EOF'
{"id":"sch_user","name":"User","fields":[
  {"id":"fld_id","name":"id","fieldType":"uuid","required":true,"constraints":{"unique":true}},
  {"id":"fld_email","name":"email","fieldType":"string","required":true}
],"relations":[]}
EOF
cat >"$TMP/wallet.json" <<'EOF'
{"id":"sch_wallet","name":"Wallet","fields":[
  {"id":"fld_balance","name":"balance","fieldType":"money","required":true,"constraints":{"min":0}}
],"relations":[{"id":"rel_owner","kind":"belongsTo","targetSchemaId":"sch_user","label":"owner"}]}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/user.json" --db "$DB" --json >/dev/null
"$BIN" schema create --path "$APP" --schema @"$TMP/wallet.json" --db "$DB" --json >/dev/null

say "== 2. start the real workspace server =="
"$BIN" open --db "$DB" --port 0 --no-watch >"$TMP/open.out" 2>"$TMP/open.err" &
SERVER_PID=$!
URL=""
for _ in $(seq 1 100); do
  URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/open.out" "$TMP/open.err" | head -n 1)"
  [[ -n "$URL" ]] && break
  sleep 0.1
done
[[ -n "$URL" ]] || fail "server did not print its URL"
say "   ui=$URL"

say "== 3. routes and the empty graph =="
curl -fsS "$URL/api/scopes/$SCOPE_ID/schemas" >"$TMP/schemas.json"
grep -q '"User"' "$TMP/schemas.json" || fail "User missing from the schema list"
grep -q '"Wallet"' "$TMP/schemas.json" || fail "Wallet missing from the schema list"
grep -q '"belongsTo"' "$TMP/schemas.json" || fail "Wallet relation missing"
grep -q '"functions"[[:space:]]*:[[:space:]]*\[\]' \
  <(curl -fsS "$URL/api/scopes/$SCOPE_ID/fn-graph.json") || fail "the project is not zero-function"

say "== 4. the embedded UI carries the schema layer =="
curl -fsS "$URL/" >"$TMP/index.html"
grep -q 'id="root"' "$TMP/index.html" || fail "index.html has no root"
curl -fsS "$URL/app.js" >"$TMP/app.js"
grep -q 'data-schema-layer' "$TMP/app.js" || fail "app.js has no schema layer"
grep -q 'data-schema-port' "$TMP/app.js" || fail "app.js has no connection ports"
grep -q 'schemaPositions' "$TMP/app.js" || fail "app.js has no saved layout"
grep -q 'schemaSizes' "$TMP/app.js" || fail "app.js has no saved sizes"
grep -q 'Add Schema' "$TMP/app.js" || fail "app.js has no Add Schema action"

say "== 5. an external CLI update reaches the live route =="
cat >"$TMP/wallet-v2.json" <<'EOF'
{"id":"sch_wallet","name":"WalletV2","description":"updated by CLI","fields":[
  {"id":"fld_balance","name":"balance","fieldType":"money","required":true,"constraints":{"min":0}}
],"relations":[{"id":"rel_owner","kind":"belongsTo","targetSchemaId":"sch_user","label":"owner"}]}
EOF
"$BIN" schema update --path "$APP" --schema @"$TMP/wallet-v2.json" --db "$DB" --json >/dev/null
curl -fsS "$URL/api/scopes/$SCOPE_ID/schemas" >"$TMP/schemas-after.json"
grep -q '"WalletV2"' "$TMP/schemas-after.json" || fail "live route missed the CLI update"
grep -q '"rel_owner"' "$TMP/schemas-after.json" || fail "live route lost the stable relation id"

say "== 6. a referenced delete is a 409 with relation ids =="
CODE="$(curl -s -o "$TMP/blocked.json" -w '%{http_code}' \
  -X DELETE "$URL/api/scopes/$SCOPE_ID/schemas/sch_user")"
[[ "$CODE" == "409" ]] || fail "referenced delete returned $CODE, expected 409"
grep -q '"rel_owner"' "$TMP/blocked.json" || fail "409 body has no relation id"

say ""
say "SCHEMA_BLOCKS_SIM_OK"
say "Browser evidence still required by VERIFY: create, edit, freeform drag + reload,"
say "wire drag/re-route/delete, duplicate/self/inverse hints, optimistic rollback, 409 panel, live poll."
