#!/usr/bin/env bash
# Canonical simulation for schema-scanning.
#
# Seeds a multi-format project (Prisma, SQL, TS, Python, Go, Rust + a generated Rust
# file), scans it, and proves schema extraction, origins, links, authored protection,
# HTTP/CLI/MCP parity and the embedded UI markers. Leaves no process behind.
set -euo pipefail

export FNSCOPE_NO_OPEN=1

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
BIN="$ROOT/target/debug/fnscope"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/fnscope-schema-scan-sim.XXXXXX")"
DB="$TMP/fnscope.db"
APP="$TMP/app"
SERVER_PID=""

say() { printf '%s\n' "$*"; }
fail() { say "SCHEMA_SCANNING_SIM_FAIL: $*"; exit 1; }

cleanup() {
  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

json() { python3 -c "$1" "$2"; }

cargo build -p fnscope --bin fnscope >/dev/null

say "== 1. seed a multi-format project =="
mkdir -p "$APP/prisma" "$APP/db" "$APP/src" "$APP/app" "$APP/internal/models" "$APP/src/generated"
cat >"$APP/prisma/schema.prisma" <<'EOF'
model User {
  id    String @id
  email String
}
model Wallet {
  id      String @id
  balance Int
  ownerId String
  owner   User   @relation(fields: [ownerId], references: [id])
}
EOF
cat >"$APP/db/tables.sql" <<'EOF'
CREATE TABLE users (
  id TEXT PRIMARY KEY,
  name TEXT
);
CREATE TABLE orders (
  id TEXT PRIMARY KEY,
  total INTEGER NOT NULL,
  user_id TEXT,
  FOREIGN KEY (user_id) REFERENCES users(id)
);
EOF
cat >"$APP/src/models.ts" <<'EOF'
export interface Account {
  id: string;
  email: string;
  displayName?: string;
}
EOF
cat >"$APP/app/models.py" <<'EOF'
from pydantic import BaseModel

class Payment(BaseModel):
    id: str
    amount: int
EOF
cat >"$APP/internal/models/models.go" <<'EOF'
package models

type Order struct {
    ID    string
    Total int
}
EOF
cat >"$APP/src/generated/models.rs" <<'EOF'
// fnscope:generated
pub struct Ledger {
    pub id: String,
    pub balance: i64,
}
EOF
cat >"$APP/src/service.ts" <<'EOF'
import { Account } from './models';

export function chargeWallet(wallet: any, amount: number): number {
  wallet.balance = wallet.balance - amount;
  return wallet.balance;
}

export function describeAccount(account: Account): string {
  return account.email;
}
EOF

"$BIN" create --path "$APP" --name scan --language TypeScript --db "$DB" --json >"$TMP/create.json"
"$BIN" scan "$APP" --db "$DB" >/dev/null

say "== 2. scan creates neutral schemas from every format =="
"$BIN" schema list --path "$APP" --db "$DB" --json >"$TMP/schemas.json"
for name in User Wallet Account Payment Order Ledger; do
  grep -q "\"$name\"" "$TMP/schemas.json" || fail "missing scanned schema $name"
done
grep -q '"origin"[[:space:]]*:[[:space:]]*"scanned"' "$TMP/schemas.json" || fail "no scanned origin"
grep -q '"origin"[[:space:]]*:[[:space:]]*"synced"' "$TMP/schemas.json" || fail "generated file is not synced"
grep -q '"sourceFile"' "$TMP/schemas.json" || fail "no sourceFile on scanned schemas"

say "== 3. relations and function touchpoints =="
python3 - "$TMP/schemas.json" <<'PY'
import json, sys
schemas = {s["name"]: s for s in json.load(open(sys.argv[1]))["schemas"]}
assert any(r["targetSchemaId"] == schemas["User"]["id"] for r in schemas["Wallet"]["relations"]), "Wallet -> User relation missing"
PY
"$BIN" schema links --path "$APP" --db "$DB" --json >"$TMP/links.json"
grep -q '"kind"' "$TMP/links.json" || fail "no schema links"
python3 - "$TMP/links.json" <<'PY'
import json, sys
links = json.load(open(sys.argv[1]))["links"]
assert links, "no links"
kinds = {l["kind"] for l in links}
assert kinds & {"reads", "writes", "creates", "deletes"}, kinds
assert all(l.get("fnId") and l.get("schemaId") for l in links), links
PY

say "== 4. authored schemas survive a rescan untouched =="
cat >"$TMP/authored.json" <<'EOF'
{"id":"sch_authored","name":"Authored","fields":[{"id":"fld_keep","name":"keep","fieldType":"string","required":true,"constraints":{"unique":true,"min":3}}],"relations":[]}
EOF
"$BIN" schema create --path "$APP" --schema @"$TMP/authored.json" --db "$DB" --json >/dev/null
"$BIN" scan "$APP" --db "$DB" >/dev/null
python3 - "$TMP/schemas.json" "$TMP/authored.json" <<'PY'
import json, sys
before = json.load(open(sys.argv[1]))["schemas"]
authored = json.load(open(sys.argv[2]))
assert not any(s["name"] == "Authored" for s in before), "unexpected pre-existing Authored"
PY
"$BIN" schema get --path "$APP" sch_authored --db "$DB" --json >"$TMP/authored-after.json"
grep -q '"unique"' "$TMP/authored-after.json" || fail "authored constraint lost"
grep -q '"min"[[:space:]]*:[[:space:]]*3' "$TMP/authored-after.json" || fail "authored min constraint lost"
grep -q '"fld_keep"' "$TMP/authored-after.json" || fail "authored field id lost"

say "== 5. the graph stays at schemaVersion 1.0.0 (checked over HTTP) =="
say "   deferred to the running server in step 6"

say "== 6. HTTP schemas carry origin and links =="
"$BIN" open --db "$DB" --port 0 --no-watch >"$TMP/open.out" 2>"$TMP/open.err" &
SERVER_PID=$!
URL=""
for _ in $(seq 1 100); do
  URL="$(sed -n 's/.*\(http:\/\/127\.0\.0\.1:[0-9][0-9]*\).*/\1/p' "$TMP/open.out" "$TMP/open.err" | head -n 1)"
  [[ -n "$URL" ]] && break
  sleep 0.1
done
[[ -n "$URL" ]] || fail "server did not print its URL"
SCOPE_ID="$(json 'import json,sys; print(json.load(open(sys.argv[1]))["scopeId"])' "$TMP/create.json")"
curl -fsS "$URL/api/scopes/$SCOPE_ID/schemas" >"$TMP/http-schemas.json"
grep -q '"origin"' "$TMP/http-schemas.json" || fail "HTTP schemas have no origin"
curl -fsS "$URL/api/scopes/$SCOPE_ID/schema-links" >"$TMP/http-links.json"
grep -q '"links"' "$TMP/http-links.json" || fail "HTTP schema-links missing"
curl -fsS "$URL/api/scopes/$SCOPE_ID/fn-graph.json" >"$TMP/http-graph.json"
grep -q '"schemaVersion"[[:space:]]*:[[:space:]]*"1.0.0"' "$TMP/http-graph.json" || fail "FnGraph schemaVersion changed"
MISSING="$(curl -s -o /dev/null -w '%{http_code}' "$URL/api/scopes/not-a-scope/schema-links")"
[[ "$MISSING" == "404" ]] || fail "unknown scope links returned $MISSING"

say "== 7. MCP list_schema_links =="
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"list_schema_links\",\"arguments\":{\"scopeId\":\"$SCOPE_ID\"}}}" \
  | "$BIN" mcp --db "$DB" >"$TMP/mcp.out" 2>"$TMP/mcp.err" || fail "MCP exited non-zero"
grep -q 'links' "$TMP/mcp.out" || fail "MCP links missing"

say "== 8. the embedded UI carries the link badges =="
curl -fsS "$URL/app.js" >"$TMP/app.js"
grep -q 'schema-links' "$TMP/app.js" || fail "app.js has no schema-links call"
grep -q 'data-schema-link' "$TMP/app.js" || fail "app.js has no schema link badge"
grep -q 'READS' "$TMP/app.js" || fail "app.js has no READS label"

say ""
say "SCHEMA_SCANNING_SIM_OK"
say "Browser evidence still required by VERIFY: scanned schemas on Node, READ/WRITE chips, authored pill survives."
