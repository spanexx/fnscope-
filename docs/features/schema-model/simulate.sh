#!/usr/bin/env bash
# Post-implementation simulation for schema-model (Feature 2).
#
# Drives the real CLI, the real scoped HTTP routes and the real MCP stdio loop
# against a temporary database, then prints SCHEMA_SIM_OK. It leaves no process,
# port or scratch directory behind.
set -euo pipefail

# Never launch a browser from the simulation.
export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-schema-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
LIVE="$TMP/live"
SAMPLE="$TMP/sample_app"
cp -R "$ROOT/tests/fixtures/sample_app" "$SAMPLE"
MCP_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "SCHEMA_SIM_FAIL: $*"; exit 1; }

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

first_id() {
  # Extracts the first generated id with the given prefix from a JSON body.
  local prefix="$1" file="$2"
  grep -o "\"${prefix}_[A-Za-z0-9._:-]*\"" "$file" | head -n 1 | tr -d '"'
}

nth_id() {
  # Extracts the nth generated id with the given prefix from a JSON body.
  local prefix="$1" file="$2" n="$3"
  grep -o "\"${prefix}_[A-Za-z0-9._:-]*\"" "$file" | sed -n "${n}p" | tr -d '"'
}

# Build incrementally so the simulation always exercises the current tree.
cargo build -p fnscope --bin fnscope >/dev/null

say "== 1. create a project and two related schemas =="
"$BIN" create --path "$APP" --name app --language Rust --db "$DB" --json >"$TMP/create.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/create.json" || fail "project create failed"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "project create returned no scopeId"

cat >"$TMP/user.json" <<'EOF'
{
  "name": "User",
  "description": "A person with an account.",
  "fields": [
    {"name": "id", "fieldType": "uuid", "required": true, "constraints": {"unique": true}},
    {"name": "email", "fieldType": "string", "required": true, "constraints": {"format": "email"}},
    {"name": "tier", "fieldType": "string", "required": false, "constraints": {"default": "free"}},
    {"name": "postalCode", "fieldType": "postal-code", "required": false, "constraints": {"tags": ["pii"]}}
  ],
  "relations": []
}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/user.json" --db "$DB" --json >"$TMP/user-create.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/user-create.json" || fail "User create failed"
USER_ID="$(first_id sch "$TMP/user-create.json")"
ID_FIELD="$(nth_id fld "$TMP/user-create.json" 1)"
EMAIL_ID="$(nth_id fld "$TMP/user-create.json" 2)"
TIER_ID="$(nth_id fld "$TMP/user-create.json" 3)"
POSTAL_ID="$(nth_id fld "$TMP/user-create.json" 4)"
[[ -n "$USER_ID" ]] || fail "User create returned no schema id"
[[ -n "$POSTAL_ID" ]] || fail "User create returned no field ids"
say "   User=$USER_ID emailField=$EMAIL_ID"

cat >"$TMP/wallet.json" <<EOF
{
  "name": "Wallet",
  "fields": [
    {"name": "balance", "fieldType": "money", "required": true, "constraints": {"min": 0}}
  ],
  "relations": [{"kind": "manyToMany", "targetSchemaId": "$USER_ID", "label": "owners"}]
}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/wallet.json" --db "$DB" --json >"$TMP/wallet-create.json"
WALLET_ID="$(first_id sch "$TMP/wallet-create.json")"
WALLET_REL="$(first_id rel "$TMP/wallet-create.json")"
[[ -n "$WALLET_ID" ]] || fail "Wallet create returned no schema id"
[[ -n "$WALLET_REL" ]] || fail "Wallet create returned no relation id"
grep -q "$USER_ID" "$TMP/wallet-create.json" || fail "Wallet lost its relation target"
grep -q 'manyToMany' "$TMP/wallet-create.json" || fail "Wallet lost its freeform relation kind"

say "== 2. list keeps creation order; get resolves the relation =="
"$BIN" schema list --path "$APP" --db "$DB" >"$TMP/list.txt"
grep -q '^User' "$TMP/list.txt" || fail "list omitted User"
grep -q '^Wallet' "$TMP/list.txt" || fail "list omitted Wallet"
USER_LINE="$(grep -n '^User' "$TMP/list.txt" | cut -d: -f1)"
WALLET_LINE="$(grep -n '^Wallet' "$TMP/list.txt" | cut -d: -f1)"
[[ "$USER_LINE" -lt "$WALLET_LINE" ]] || fail "list did not keep creation order"
"$BIN" schema get --path "$APP" "$WALLET_ID" --db "$DB" >"$TMP/get.txt"
grep -q "$USER_ID" "$TMP/get.txt" || fail "get did not resolve the relation target"
grep -q 'manyToMany' "$TMP/get.txt" || fail "get lost the freeform relation kind"
grep -q 'money' "$TMP/get.txt" || fail "get lost the freeform field type"
grep -q 'min' "$TMP/get.txt" || fail "get lost the freeform constraint"

say "== 3. update keeps every id and adds a field =="
cat >"$TMP/user-v2.json" <<EOF
{
  "id": "$USER_ID",
  "name": "User",
  "fields": [
    {"id": "$ID_FIELD", "name": "id", "fieldType": "uuid", "required": true, "constraints": {"unique": true}},
    {"id": "$EMAIL_ID", "name": "email", "fieldType": "string", "required": true},
    {"id": "$TIER_ID", "name": "tier", "fieldType": "string", "required": false, "constraints": {"default": "free"}},
    {"id": "$POSTAL_ID", "name": "postalCode", "fieldType": "postal-code", "required": false, "constraints": {"tags": ["pii"]}},
    {"name": "createdAt", "fieldType": "datetime", "required": true}
  ],
  "relations": []
}
EOF
"$BIN" schema update --path "$APP" --schema @"$TMP/user-v2.json" --db "$DB" --json >"$TMP/user-update.json"
for id in "$ID_FIELD" "$EMAIL_ID" "$TIER_ID" "$POSTAL_ID"; do
  grep -q "$id" "$TMP/user-update.json" || fail "update changed the kept field id $id"
done
[[ "$(grep -o '"fieldType"' "$TMP/user-update.json" | wc -l)" -eq 5 ]] || fail "update did not replace fields"
"$BIN" schema get --path "$APP" "$USER_ID" --db "$DB" --json >"$TMP/user-get.json"
for id in "$ID_FIELD" "$EMAIL_ID" "$TIER_ID" "$POSTAL_ID"; do
  grep -q "$id" "$TMP/user-get.json" || fail "get lost the stable field id $id"
done
grep -q 'postal-code' "$TMP/user-get.json" || fail "get lost the custom field type"
grep -q '"tags"' "$TMP/user-get.json" || fail "get lost the freeform tags constraint"
grep -q '"unique"' "$TMP/user-get.json" || fail "get lost the unique constraint"
grep -q '"default"' "$TMP/user-get.json" || fail "get lost the default constraint"

say "== 4. validation and duplicate ids are refused =="
expect_refused() {
  local body="$1" label="$2"
  if "$BIN" schema create --path "$APP" --schema "$body" --db "$DB" >/dev/null 2>&1; then
    fail "$label"
  fi
}
cat >"$TMP/bad.json" <<'EOF'
{"name": "Broken", "fields": [
  {"name": "a", "fieldType": "string"},
  {"name": " A ", "fieldType": "integer"}
]}
EOF
if "$BIN" schema create --path "$APP" --schema @"$TMP/bad.json" --db "$DB" >/dev/null 2>&1; then
  fail "duplicate field names were accepted"
fi
expect_refused '{"name":"","fields":[]}' "a blank schema name was accepted"
expect_refused '{"name":"X","fields":[{"name":"","fieldType":"string"}]}' "a blank field name was accepted"
expect_refused '{"name":"X","fields":[{"name":"a","fieldType":""}]}' "a blank fieldType was accepted"
expect_refused '{"name":"X","fields":[],"relations":[{"kind":"","targetSchemaId":"sch_x"}]}' "a blank relation kind was accepted"
expect_refused '{"id":"bad/id","name":"X","fields":[]}' "an id containing a slash was accepted"
expect_refused '{"name":"X","fields":[],"relations":[{"kind":"hasOne","targetSchemaId":"sch_absent"}]}' "an unknown relation target was accepted"
cat >"$TMP/duplicate.json" <<EOF
{"id": "$USER_ID", "name": "User again", "fields": []}
EOF
if "$BIN" schema create --path "$APP" --schema @"$TMP/duplicate.json" --db "$DB" >/dev/null 2>&1; then
  fail "a duplicate schema id was accepted"
fi
[[ "$("$BIN" schema list --path "$APP" --db "$DB" | grep -c '^')" -eq 2 ]] || fail "a refused write changed the list"

say "== 5. delete is blocked while referenced, and nothing changes =="
if "$BIN" schema delete --path "$APP" "$USER_ID" --db "$DB" >/dev/null 2>"$TMP/blocked.err"; then
  fail "a referenced schema was deleted"
fi
grep -q 'Wallet' "$TMP/blocked.err" || fail "blocked delete did not name the referrer"
grep -q "$WALLET_REL" "$TMP/blocked.err" || fail "blocked delete did not name the relation id"
"$BIN" schema get --path "$APP" "$USER_ID" --db "$DB" --json >"$TMP/user-after-block.json"
"$BIN" schema get --path "$APP" "$WALLET_ID" --db "$DB" --json >"$TMP/wallet-after-block.json"
grep -q "$USER_ID" "$TMP/user-after-block.json" || fail "blocked delete changed User"
grep -q "$WALLET_REL" "$TMP/wallet-after-block.json" || fail "blocked delete changed Wallet"

say "== 5b. update removes a relation row =="
cat >"$TMP/note.json" <<EOF
{"name": "Note", "fields": [{"name": "body", "fieldType": "text", "required": true}],
 "relations": [{"kind": "belongsTo", "targetSchemaId": "$USER_ID", "label": "author"}]}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/note.json" --db "$DB" --json >"$TMP/note-create.json"
NOTE_ID="$(first_id sch "$TMP/note-create.json")"
NOTE_FIELD="$(first_id fld "$TMP/note-create.json")"
NOTE_REL="$(first_id rel "$TMP/note-create.json")"
[[ -n "$NOTE_REL" ]] || fail "Note create returned no relation id"
cat >"$TMP/note-v2.json" <<EOF
{"id": "$NOTE_ID", "name": "Note",
 "fields": [{"id": "$NOTE_FIELD", "name": "body", "fieldType": "text", "required": true}],
 "relations": []}
EOF
"$BIN" schema update --path "$APP" --schema @"$TMP/note-v2.json" --db "$DB" --json >"$TMP/note-update.json"
grep -q "$NOTE_FIELD" "$TMP/note-update.json" || fail "Note update lost its field id"
if grep -q 'targetSchemaId' "$TMP/note-update.json"; then
  fail "Note update did not remove the relation"
fi
"$BIN" schema delete --path "$APP" "$NOTE_ID" --db "$DB" --json >/dev/null

say "== 6. re-scan preserves two schemas and their relation byte-for-byte =="
"$BIN" create --path "$SAMPLE" --name sample --language TypeScript --db "$DB" --json >"$TMP/sample-create.json"
cat >"$TMP/keep.json" <<'EOF'
{"name": "Keep", "fields": [{"name": "value", "fieldType": "string", "required": true}]}
EOF
"$BIN" schema create --path "$SAMPLE" --schema @"$TMP/keep.json" --db "$DB" --json >"$TMP/keep-create.json"
KEEP_ID="$(first_id sch "$TMP/keep-create.json")"
cat >"$TMP/ref.json" <<EOF
{"name": "Ref", "fields": [{"name": "value", "fieldType": "string"}],
 "relations": [{"kind": "hasOne", "targetSchemaId": "$KEEP_ID"}]}
EOF
"$BIN" schema create --path "$SAMPLE" --schema @"$TMP/ref.json" --db "$DB" --json >"$TMP/ref-create.json"
"$BIN" schema list --path "$SAMPLE" --db "$DB" --json >"$TMP/sample-before.json"
"$BIN" scan "$SAMPLE" --db "$DB" >"$TMP/sample-scan.log" 2>&1 || fail "re-scan of the sample app failed"
"$BIN" schema list --path "$SAMPLE" --db "$DB" --json >"$TMP/sample-after.json"
cmp -s "$TMP/sample-before.json" "$TMP/sample-after.json" || fail "re-scan changed the schema rows"
FUNCTIONS="$(python3 - "$DB" <<'PY'
import sqlite3, sys
connection = sqlite3.connect(sys.argv[1])
print(connection.execute("SELECT function_count FROM projects WHERE label = 'sample'").fetchone()[0])
PY
)"
[[ "$FUNCTIONS" -gt 0 ]] || fail "re-scan did not replace the function graph"

say "== 7. MCP over stdio + live HTTP =="
"$BIN" create --path "$LIVE" --name live --language Go --db "$DB" --json >"$TMP/live-create.json"
LIVE_SCOPE="$(json_string scopeId "$TMP/live-create.json")"
[[ -n "$LIVE_SCOPE" ]] || fail "live project create returned no scopeId"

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
notify() { printf '%s\n' "$1" >&"$MCP_IN"; }

RPC_INIT="$(rpc '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sim","version":"1"}}}')"
grep -q '"protocolVersion"' <<<"$RPC_INIT" || fail "initialize has no protocolVersion"
notify '{"jsonrpc":"2.0","method":"notifications/initialized"}'

RPC_TOOLS="$(rpc '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}')"
for tool in list_schemas create_schema update_schema delete_schema; do
  grep -q "\"$tool\"" <<<"$RPC_TOOLS" || fail "tools/list omitted $tool"
done

RPC_CREATE="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"create_schema\",\"arguments\":{\"path\":\"$LIVE\",\"schema\":{\"name\":\"Product\",\"fields\":[{\"name\":\"sku\",\"fieldType\":\"string\",\"required\":true}],\"relations\":[]}}}}")"
grep -q '"isError":false' <<<"$RPC_CREATE" || fail "MCP create_schema failed: $RPC_CREATE"
grep -q 'Product' <<<"$RPC_CREATE" || fail "MCP create_schema lost the name"
PRODUCT_ID="$(grep -o 'sch_[A-Za-z0-9._:-]*' <<<"$RPC_CREATE" | head -n 1)"
[[ -n "$PRODUCT_ID" ]] || fail "MCP create_schema returned no schema id"

RPC_UPDATE="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"update_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schema\":{\"id\":\"$PRODUCT_ID\",\"name\":\"Product\",\"fields\":[{\"name\":\"sku\",\"fieldType\":\"string\",\"required\":true},{\"name\":\"price\",\"fieldType\":\"money\",\"required\":true}],\"relations\":[]}}}}")"
grep -q '"isError":false' <<<"$RPC_UPDATE" || fail "MCP update_schema failed: $RPC_UPDATE"
grep -q 'price' <<<"$RPC_UPDATE" || fail "MCP update_schema lost the new field"

RPC_LIST="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"list_schemas\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\"}}}")"
grep -q 'Product' <<<"$RPC_LIST" || fail "MCP list_schemas missed Product"

say "== 8. HTTP statuses =="
curl -fsS "$URL/api/scopes/$LIVE_SCOPE/schemas" >"$TMP/http-list.json"
grep -q 'Product' "$TMP/http-list.json" || fail "HTTP list missed the MCP schema"

CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$URL/api/scopes/$LIVE_SCOPE/schemas" \
  -H 'Content-Type: application/json' \
  -d "{\"id\":\"$PRODUCT_ID\",\"name\":\"Product again\",\"fields\":[]}")"
[[ "$CODE" == "409" ]] || fail "duplicate schema returned $CODE, expected 409"

CODE="$(curl -s -o /dev/null -w '%{http_code}' -X PUT "$URL/api/scopes/$LIVE_SCOPE/schemas/sch_absent" \
  -H 'Content-Type: application/json' -d '{"name":"Ghost","fields":[]}')"
[[ "$CODE" == "404" ]] || fail "unknown schema update returned $CODE, expected 404"

CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$URL/api/scopes/$LIVE_SCOPE/schemas" \
  -H 'Content-Type: application/json' \
  -d '{"name":"Bad","fields":[{"name":"a","fieldType":"string"},{"name":" A ","fieldType":"int"}]}')"
[[ "$CODE" == "400" ]] || fail "invalid schema returned $CODE, expected 400"

CODE="$(curl -s -o /dev/null -w '%{http_code}' "$URL/api/scopes/project-0000000000000000/schemas")"
[[ "$CODE" == "404" ]] || fail "unknown scope returned $CODE, expected 404"

curl -fsS -X POST "$URL/api/scopes/$LIVE_SCOPE/schemas" -H 'Content-Type: application/json' \
  -d "{\"name\":\"Owner\",\"fields\":[]}" >"$TMP/owner.json"
OWNER_ID="$(first_id sch "$TMP/owner.json")"
curl -fsS -X POST "$URL/api/scopes/$LIVE_SCOPE/schemas" -H 'Content-Type: application/json' \
  -d "{\"name\":\"Item\",\"fields\":[],\"relations\":[{\"kind\":\"belongsTo\",\"targetSchemaId\":\"$OWNER_ID\"}]}" \
  >"$TMP/item.json"
ITEM_ID="$(first_id sch "$TMP/item.json")"
ITEM_REL="$(first_id rel "$TMP/item.json")"
[[ -n "$ITEM_REL" ]] || fail "Item create returned no relation id"
CODE="$(curl -s -o "$TMP/http-blocked.json" -w '%{http_code}' -X DELETE "$URL/api/scopes/$LIVE_SCOPE/schemas/$OWNER_ID")"
[[ "$CODE" == "409" ]] || fail "referenced HTTP delete returned $CODE, expected 409"
grep -q 'referrers' "$TMP/http-blocked.json" || fail "409 body has no referrers"
grep -q "$ITEM_REL" "$TMP/http-blocked.json" || fail "409 body has no relation id"
curl -fsS "$URL/api/scopes/$LIVE_SCOPE/schemas" >"$TMP/http-after-block.json"
grep -q "$OWNER_ID" "$TMP/http-after-block.json" || fail "blocked HTTP delete changed Owner"
grep -q "$ITEM_REL" "$TMP/http-after-block.json" || fail "blocked HTTP delete changed Item"
curl -fsS -X DELETE "$URL/api/scopes/$LIVE_SCOPE/schemas/$ITEM_ID" >/dev/null
curl -fsS -X DELETE "$URL/api/scopes/$LIVE_SCOPE/schemas/$OWNER_ID" >/dev/null

say "== 9. a separate CLI forwards to the running server =="
cat >"$TMP/order.json" <<'EOF'
{"name": "Order", "fields": [{"name": "total", "fieldType": "money", "required": true}]}
EOF
"$BIN" schema create --path "$LIVE" --schema @"$TMP/order.json" --db "$DB" --json >"$TMP/forward.json"
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/forward.json" || fail "forwarded CLI create failed"
curl -fsS "$URL/api/scopes/$LIVE_SCOPE/schemas" >"$TMP/forward-list.json"
grep -q 'Order' "$TMP/forward-list.json" || fail "active server did not see the forwarded schema"

say "== 9b. a live 404 is surfaced, not retried locally =="
mkdir -p "$TMP/unregistered"
if "$BIN" schema list --path "$TMP/unregistered" --db "$DB" >/dev/null 2>"$TMP/live404.err"; then
  fail "CLI accepted an unregistered live scope"
fi
grep -q 'unknown scope' "$TMP/live404.err" || fail "live 404 was not surfaced: $(cat "$TMP/live404.err")"

say "== 9c. the same record crosses HTTP, CLI and MCP =="
curl -fsS -X POST "$URL/api/scopes/$LIVE_SCOPE/schemas" -H 'Content-Type: application/json' \
  -d '{"name":"Bridge","fields":[{"name":"sku","fieldType":"string","required":true}]}' \
  >"$TMP/bridge-create.json"
BRIDGE_ID="$(first_id sch "$TMP/bridge-create.json")"
BRIDGE_FIELD="$(first_id fld "$TMP/bridge-create.json")"
[[ -n "$BRIDGE_ID" && -n "$BRIDGE_FIELD" ]] || fail "HTTP Bridge create returned no ids"
"$BIN" schema get --path "$LIVE" "$BRIDGE_ID" --db "$DB" --json >"$TMP/bridge-cli.json"
grep -q "$BRIDGE_ID" "$TMP/bridge-cli.json" || fail "CLI read a different Bridge id"
grep -q "$BRIDGE_FIELD" "$TMP/bridge-cli.json" || fail "CLI read a different Bridge field id"
RPC_BRIDGE="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"tools/call\",\"params\":{\"name\":\"update_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schema\":{\"id\":\"$BRIDGE_ID\",\"name\":\"Bridge\",\"fields\":[{\"id\":\"$BRIDGE_FIELD\",\"name\":\"sku\",\"fieldType\":\"string\",\"required\":true},{\"name\":\"weight\",\"fieldType\":\"decimal\",\"required\":false}],\"relations\":[]}}}}")"
grep -q '"isError":false' <<<"$RPC_BRIDGE" || fail "MCP Bridge update failed: $RPC_BRIDGE"
grep -q "$BRIDGE_FIELD" <<<"$RPC_BRIDGE" || fail "MCP Bridge update changed the field id"
curl -fsS "$URL/api/scopes/$LIVE_SCOPE/schemas" >"$TMP/bridge-http.json"
grep -q "$BRIDGE_ID" "$TMP/bridge-http.json" || fail "HTTP list lost the Bridge id"
grep -q 'decimal' "$TMP/bridge-http.json" || fail "HTTP list lost the MCP update"
[[ "$(grep -o '"fieldType"' "$TMP/bridge-http.json" | wc -l)" -ge 2 ]] || fail "Bridge fields did not reach HTTP"

say "== 10. MCP delete is blocked by a live relation =="
RPC_OWNER="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"tools/call\",\"params\":{\"name\":\"create_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schema\":{\"name\":\"Parent\",\"fields\":[]}}}}")"
PARENT_ID="$(grep -o 'sch_[A-Za-z0-9._:-]*' <<<"$RPC_OWNER" | head -n 1)"
[[ -n "$PARENT_ID" ]] || fail "MCP parent create returned no id"
RPC_CHILD="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"name\":\"create_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schema\":{\"name\":\"Child\",\"fields\":[],\"relations\":[{\"kind\":\"hasMany\",\"targetSchemaId\":\"$PARENT_ID\"}]}}}}")"
CHILD_ID="$(grep -o 'sch_[A-Za-z0-9._:-]*' <<<"$RPC_CHILD" | head -n 1)"
CHILD_REL="$(grep -o 'rel_[A-Za-z0-9._:-]*' <<<"$RPC_CHILD" | head -n 1)"
[[ -n "$CHILD_REL" ]] || fail "MCP child create returned no relation id"
RPC_BLOCKED="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"tools/call\",\"params\":{\"name\":\"delete_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schemaId\":\"$PARENT_ID\"}}}")"
grep -q '"isError":true' <<<"$RPC_BLOCKED" || fail "MCP deleted a referenced schema"
grep -q 'referenced' <<<"$RPC_BLOCKED" || fail "MCP blocked delete did not explain the referrer"
grep -q "$CHILD_REL" <<<"$RPC_BLOCKED" || fail "MCP blocked delete did not name the relation id"
RPC_DELETE_CHILD="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"tools/call\",\"params\":{\"name\":\"delete_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schemaId\":\"$CHILD_ID\"}}}")"
grep -q '"isError":false' <<<"$RPC_DELETE_CHILD" || fail "MCP child delete failed"
RPC_DELETE_PARENT="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"tools/call\",\"params\":{\"name\":\"delete_schema\",\"arguments\":{\"scopeId\":\"$LIVE_SCOPE\",\"schemaId\":\"$PARENT_ID\"}}}")"
grep -q '"isError":false' <<<"$RPC_DELETE_PARENT" || fail "MCP parent delete failed"

say "== 11. delete in dependency order and forget cleanup =="
"$BIN" schema delete --path "$APP" "$WALLET_ID" --db "$DB" --json >/dev/null
"$BIN" schema delete --path "$APP" "$USER_ID" --db "$DB" --json >/dev/null
"$BIN" schema list --path "$APP" --db "$DB" --json | grep -q '"schemas":\[\]' || fail "CLI delete left schemas"

"$BIN" create --path "$TMP/cleanup" --name cleanup --language Rust --db "$DB" --json >/dev/null
"$BIN" schema create --path "$TMP/cleanup" --schema @"$TMP/keep.json" --db "$DB" --json >/dev/null
CLEANUP_ID="$(python3 - "$DB" <<'PY'
import sqlite3, sys
connection = sqlite3.connect(sys.argv[1])
print(connection.execute("SELECT id FROM projects WHERE label = 'cleanup'").fetchone()[0])
PY
)"
"$BIN" forget "$TMP/cleanup" --db "$DB" >/dev/null
python3 - "$DB" "$CLEANUP_ID" <<'PY'
import sqlite3, sys
connection = sqlite3.connect(sys.argv[1])
for table in ("schemas", "schema_fields", "schema_relations"):
    count = connection.execute(
        f"SELECT COUNT(*) FROM {table} WHERE project_id = ?", (sys.argv[2],)
    ).fetchone()[0]
    if count:
        raise SystemExit(f"SCHEMA_SIM_FAIL: {table} kept {count} rows after forget")
PY

say "== 12. no orphan schema rows and a clean marker =="
python3 - "$DB" <<'PY'
import sqlite3, sys
connection = sqlite3.connect(sys.argv[1])
for table in ("schemas", "schema_fields", "schema_relations"):
    orphans = connection.execute(
        f"SELECT COUNT(*) FROM {table} WHERE project_id NOT IN (SELECT id FROM projects)"
    ).fetchone()[0]
    if orphans:
        raise SystemExit(f"SCHEMA_SIM_FAIL: {table} kept {orphans} orphan rows")
PY

say ""
say "SCHEMA_SIM_OK"
