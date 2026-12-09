#!/usr/bin/env bash
# Canonical simulation for draft-functions (Feature 4).
#
# Seeds a project and two schemas, starts the real server, then proves draft CRUD
# over HTTP, the protected schema delete, CLI and MCP parity, the built UI markers
# and a live CLI update. Browser interaction evidence lives in VERIFY. Leaves no
# process or directory behind.
set -euo pipefail

export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-draft-fn-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
SERVER_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "DRAFT_FUNCTIONS_SIM_FAIL: $*"; exit 1; }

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

say "== 1. seed a project with User and Wallet =="
"$BIN" create --path "$APP" --name app --language TypeScript --db "$DB" --json >"$TMP/create.json"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "create returned no scopeId"

cat >"$TMP/user.json" <<'EOF'
{"id":"sch_user","name":"User","fields":[{"id":"fld_email","name":"email","fieldType":"string","required":true}],"relations":[]}
EOF
cat >"$TMP/wallet.json" <<'EOF'
{"id":"sch_wallet","name":"Wallet","fields":[{"id":"fld_balance","name":"balance","fieldType":"money","required":true}],"relations":[]}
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

say "== 3. a minimal create generates a stable dfn_ id =="
CREATE_CODE="$(curl -s -o "$TMP/draft.json" -w '%{http_code}' -X POST \
  -H 'content-type: application/json' \
  -d '{"kind":"controller","name":"POST /checkout"}' \
  "$URL/api/scopes/$SCOPE_ID/drafts")"
[[ "$CREATE_CODE" == "201" ]] || fail "minimal create returned $CREATE_CODE"
FN_ID="$(json_string id "$TMP/draft.json")"
[[ "$FN_ID" == dfn_* ]] || fail "create returned no generated dfn_ id"

say "== 4. update replaces inputs, steps and edges; ids stay stable =="
cat >"$TMP/draft-v2.json" <<EOF
{"id":"$FN_ID","kind":"controller","name":"POST /checkout","module":"CheckoutModule",
 "inputs":[{"id":"inp_amount","name":"amount","fieldType":"int","required":true}],
 "steps":[{"id":"stp_load","title":"load wallet"},{"id":"stp_charge","title":"charge"}],
 "returns":"Receipt","errors":["InsufficientFundsError"],
 "edges":[{"id":"fse_wallet","fnId":"$FN_ID","targetSchemaId":"sch_wallet","kind":"mutates","label":"balance"}]}
EOF
curl -fsS -X PUT -H 'content-type: application/json' -d @"$TMP/draft-v2.json" \
  "$URL/api/scopes/$SCOPE_ID/drafts/$FN_ID" >"$TMP/draft-after.json"
grep -q '"inp_amount"' "$TMP/draft-after.json" || fail "input id was not preserved"
grep -q '"stp_charge"' "$TMP/draft-after.json" || fail "step id was not preserved"
grep -q '"fse_wallet"' "$TMP/draft-after.json" || fail "edge id was not preserved"
grep -q '"CheckoutModule"' "$TMP/draft-after.json" || fail "module missing"

say "== 5. list returns the draft; a duplicate create is 409 =="
curl -fsS "$URL/api/scopes/$SCOPE_ID/drafts" >"$TMP/list.json"
grep -q "\"$FN_ID\"" "$TMP/list.json" || fail "list missed the draft"
DUP_CODE="$(curl -s -o "$TMP/dup.json" -w '%{http_code}' -X POST \
  -H 'content-type: application/json' -d @"$TMP/draft-v2.json" \
  "$URL/api/scopes/$SCOPE_ID/drafts")"
[[ "$DUP_CODE" == "409" ]] || fail "duplicate create returned $DUP_CODE"

say "== 6. a draft edge blocks the schema delete with edge ids =="
DELETE_CODE="$(curl -s -o "$TMP/blocked.json" -w '%{http_code}' \
  -X DELETE "$URL/api/scopes/$SCOPE_ID/schemas/sch_wallet")"
[[ "$DELETE_CODE" == "409" ]] || fail "draft-blocked delete returned $DELETE_CODE"
grep -q '"draftReferrers"' "$TMP/blocked.json" || fail "409 body has no draftReferrers"
grep -q '"fse_wallet"' "$TMP/blocked.json" || fail "409 body has no edge id"

say "== 7. CLI list/get forwards to the live server =="
"$BIN" draft list --path "$APP" --db "$DB" --json >"$TMP/cli-list.json"
grep -q "\"$FN_ID\"" "$TMP/cli-list.json" || fail "CLI list missed the draft"
"$BIN" draft get --path "$APP" "$FN_ID" --db "$DB" --json >"$TMP/cli-get.json"
grep -q '"stp_charge"' "$TMP/cli-get.json" || fail "CLI get lost the steps"

say "== 8. MCP lists drafts on stdio =="
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"list_drafts\",\"arguments\":{\"scopeId\":\"$SCOPE_ID\"}}}" \
  | "$BIN" mcp --db "$DB" >"$TMP/mcp.out" 2>"$TMP/mcp.err" || fail "MCP exited non-zero"
grep -q 'POST /checkout' "$TMP/mcp.out" || fail "MCP list_drafts missed the draft"

say "== 9. a live CLI rename reaches the HTTP list =="
cat >"$TMP/draft-v3.json" <<EOF
{"id":"$FN_ID","kind":"controller","name":"POST /checkout v2","module":"CheckoutModule",
 "inputs":[{"id":"inp_amount","name":"amount","fieldType":"int","required":true}],
 "steps":[{"id":"stp_load","title":"load wallet"},{"id":"stp_charge","title":"charge"}],
 "returns":"Receipt","errors":["InsufficientFundsError"],
 "edges":[{"id":"fse_wallet","fnId":"$FN_ID","targetSchemaId":"sch_wallet","kind":"mutates","label":"balance"}]}
EOF
"$BIN" draft update --path "$APP" --draft @"$TMP/draft-v3.json" --db "$DB" --json >/dev/null
curl -fsS "$URL/api/scopes/$SCOPE_ID/drafts" >"$TMP/list-live.json"
grep -q 'POST /checkout v2' "$TMP/list-live.json" || fail "live route missed the CLI update"

say "== 10. the embedded UI carries the draft layer =="
curl -fsS "$URL/app.js" >"$TMP/app.js"
grep -q 'data-draft-layer' "$TMP/app.js" || fail "app.js has no draft layer"
grep -q 'data-draft-card' "$TMP/app.js" || fail "app.js has no draft cards"
grep -q 'draftPositions' "$TMP/app.js" || fail "app.js has no saved draft layout"
grep -q 'draftSizes' "$TMP/app.js" || fail "app.js has no saved draft sizes"
grep -q 'Add Draft' "$TMP/app.js" || fail "app.js has no Add Draft action"

say ""
say "DRAFT_FUNCTIONS_SIM_OK"
say "Browser evidence still required by VERIFY: create/edit/save, module grouping,"
say "resize/minimize, hover, edge drag + duplicate warning, schema-delete panel, live poll."
