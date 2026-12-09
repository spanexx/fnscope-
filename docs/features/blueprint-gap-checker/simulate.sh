#!/usr/bin/env bash
# Canonical simulation for blueprint-gap-checker (Feature 5).
#
# Seeds a blueprint whose Wallet.balance is a float and whose wired draft has two
# write steps and no error branches, then proves the deterministic findings and
# patches through the CLI, applies both patches, re-checks, and exercises the HTTP
# route, MCP tool and embedded UI markers. Leaves no process behind.
set -euo pipefail

export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-bp-check-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
SERVER_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "BLUEPRINT_CHECK_SIM_FAIL: $*"; exit 1; }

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

say "== 1. seed a project with User, a float Wallet and a wired draft =="
"$BIN" create --path "$APP" --name app --language TypeScript --db "$DB" --json >"$TMP/create.json"
SCOPE_ID="$(json_string scopeId "$TMP/create.json")"
[[ -n "$SCOPE_ID" ]] || fail "create returned no scopeId"

cat >"$TMP/user.json" <<'EOF'
{"id":"sch_user","name":"User","fields":[{"id":"fld_id","name":"id","fieldType":"uuid","required":true,"constraints":{"unique":true}}],"relations":[]}
EOF
cat >"$TMP/wallet.json" <<'EOF'
{"id":"sch_wallet","name":"Wallet","fields":[{"id":"fld_balance","name":"balance","fieldType":"float","required":true}],"relations":[]}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/user.json" --db "$DB" --json >/dev/null
"$BIN" schema create --path "$APP" --schema @"$TMP/wallet.json" --db "$DB" --json >/dev/null
cat >"$TMP/draft.json" <<'EOF'
{"kind":"controller","name":"POST /checkout","module":"CheckoutModule",
 "inputs":[{"name":"amount","fieldType":"float","required":true}],
 "steps":[{"title":"persist the order"},{"title":"update the wallet balance"}],
 "returns":"Receipt","errors":[],
 "edges":[{"targetSchemaId":"sch_wallet","kind":"mutates","label":"balance"}]}
EOF
"$BIN" draft create --path "$APP" --draft @"$TMP/draft.json" --db "$DB" --json >"$TMP/draft-created.json"
FN_ID="$(json_string id "$TMP/draft-created.json")"
[[ -n "$FN_ID" ]] || fail "draft create returned no id"

say "== 2. the checker reports the three expected findings =="
"$BIN" check --path "$APP" --db "$DB" --json >"$TMP/check.json"
grep -q '"money_as_float"' "$TMP/check.json" || fail "money_as_float missing"
grep -q '"mutation_without_error_branch"' "$TMP/check.json" || fail "mutation_without_error_branch missing"
grep -q '"multi_mutation_transaction"' "$TMP/check.json" || fail "multi_mutation_transaction missing"
grep -q '"fld_balance"' "$TMP/check.json" || fail "field target id missing"

say "== 3. apply the schema patch and re-check =="
python3 - "$TMP/check.json" "$TMP/schema-patch.json" <<'PY'
import json, sys
check = json.load(open(sys.argv[1]))
patch = next(f["patch"] for f in check["findings"] if f["rule"] == "money_as_float")
assert patch["resource"] == "schema" and patch["id"] == "sch_wallet", patch
json.dump(patch["body"], open(sys.argv[2], "w"))
PY
"$BIN" schema update --path "$APP" --schema @"$TMP/schema-patch.json" --db "$DB" --json >/dev/null
"$BIN" check --path "$APP" --db "$DB" --json >"$TMP/check-after-schema.json"
grep -q '"money_as_float"' "$TMP/check-after-schema.json" && fail "money_as_float survived the patch"
grep -q '"integer"' "$TMP/schema-patch.json" || fail "patch did not set an integer type"

say "== 4. apply the draft patch and re-check =="
python3 - "$TMP/check-after-schema.json" "$TMP/draft-patch.json" <<'PY'
import json, sys
check = json.load(open(sys.argv[1]))
patch = next(f["patch"] for f in check["findings"] if f["rule"] == "mutation_without_error_branch")
assert patch["resource"] == "draft", patch
json.dump(patch["body"], open(sys.argv[2], "w"))
PY
"$BIN" draft update --path "$APP" --draft @"$TMP/draft-patch.json" --db "$DB" --json >/dev/null
"$BIN" check --path "$APP" --db "$DB" --json >"$TMP/check-after-draft.json"
grep -q '"mutation_without_error_branch"' "$TMP/check-after-draft.json" && fail "error-branch finding survived"
grep -q '"UnexpectedError"' "$TMP/draft-patch.json" || fail "patch did not add the error branch"

say "== 5. start the server and call the check route =="
"$BIN" open --db "$DB" --port 0 --no-watch >"$TMP/open.out" 2>"$TMP/open.err" &
SERVER_PID=$!
URL=""
for _ in $(seq 1 100); do
  URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/open.out" "$TMP/open.err" | head -n 1)"
  [[ -n "$URL" ]] && break
  sleep 0.1
done
[[ -n "$URL" ]] || fail "server did not print its URL"
CODE="$(curl -s -o "$TMP/http-check.json" -w '%{http_code}' -X POST \
  "$URL/api/scopes/$SCOPE_ID/blueprint/check")"
[[ "$CODE" == "200" ]] || fail "check route returned $CODE"
grep -q '"findings"' "$TMP/http-check.json" || fail "route body has no findings"
grep -q '"checked"' "$TMP/http-check.json" || fail "route body has no counts"
MISSING="$(curl -s -o /dev/null -w '%{http_code}' -X POST \
  "$URL/api/scopes/not-a-scope/blueprint/check")"
[[ "$MISSING" == "404" ]] || fail "unknown scope returned $MISSING"

say "== 6. MCP check_blueprint returns the same shape =="
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"check_blueprint\",\"arguments\":{\"scopeId\":\"$SCOPE_ID\"}}}" \
  | "$BIN" mcp --db "$DB" >"$TMP/mcp.out" 2>"$TMP/mcp.err" || fail "MCP exited non-zero"
grep -q 'multi_mutation_transaction' "$TMP/mcp.out" || { say '--- mcp.out'; cat "$TMP/mcp.out"; say '--- mcp.err'; cat "$TMP/mcp.err"; fail "MCP check_blueprint missed the findings"; }

say "== 7. an empty project has zero findings =="
EMPTY="$TMP/empty"
"$BIN" create --path "$EMPTY" --name empty --language Rust --db "$TMP/empty.db" --json >/dev/null
"$BIN" check --path "$EMPTY" --db "$TMP/empty.db" --json >"$TMP/empty-check.json"
grep -q '"findings"[[:space:]]*:[[:space:]]*\[\]' "$TMP/empty-check.json" || fail "empty snapshot has findings"

say "== 8. the embedded UI carries the inspect action and badges =="
curl -fsS "$URL/app.js" >"$TMP/app.js"
grep -q 'Inspect Blueprint' "$TMP/app.js" || fail "app.js has no Inspect Blueprint action"
grep -q 'data-blueprint-badge' "$TMP/app.js" || fail "app.js has no finding badges"
grep -q 'blueprint/check' "$TMP/app.js" || fail "app.js has no check route call"

say ""
say "BLUEPRINT_CHECK_SIM_OK"
say "Browser evidence still required by VERIFY: inspect, apply fix, badge, rerun, no console errors."
