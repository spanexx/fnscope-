# PRD-TRD: Schema Model & Storage

**Slug:** schema-model
**Status:** Approved
**Date:** 2026-12-08

## Why This Exists

fnscope can scan code and describe the functions that already exist, but it cannot
describe the data those functions move. Someone designing a system before writing it
has no place to say "a User has an email and a Wallet belongs to a User". Today that
knowledge lives in chat, in a notes file, or only in a framework-specific schema that
fnscope cannot read without locking itself to that framework.

This feature adds the neutral data backbone: named schemas, their fields, and the
relations between them, saved in the same local SQLite store as the project. It is
deliberately not a UI feature and not a code generator. It is the model and the three
ways to reach it (HTTP, CLI, MCP), so the visual Schema Blocks in Feature 3 and any
future generation step read one stable truth instead of inventing their own.

Without this, later authoring features would invent their own schema shape, ids would drift between the canvas and agents, and re-scanning could erase design work.

## Behavioral Spec

### Scenario 1: Create schemas in order

**Given** a created project selected by its folder
**When** the author creates `User` (four fields) and then `Wallet` with a relation to `User`
**Then** both schemas are listed in creation order, every record, field and relation has a stable
`id`, and the relation resolves to the `User` schema.

### Scenario 2: Stable ids across an update

**Given** the `User` schema from Scenario 1
**When** the author sends it back with the same field ids plus one new `createdAt`
field
**Then** the four original field ids are unchanged, `createdAt` gets a new id, and a later `get` returns the same ids.

### Scenario 3: Freeform, language-neutral values

**Given** a schema using types `uuid`, `money`, `datetime` and custom `postal-code`, kind
`manyToMany`, and constraints `unique`, `min`, `default`, `tags`
**When** it is saved and read back
**Then** every value round-trips unchanged and no unknown type, kind or key is rejected.

### Scenario 4: Validation rejects bad shape

**Given** a schema body
**When** a name, field name, `fieldType` or relation `kind` is blank, two field names differ
only by case and spaces, an id contains `/`, or a relation target is absent
**Then** the write is refused (`400`, non-zero CLI exit, or `isError:true`) and the store is unchanged.

### Scenario 5: Duplicate create is refused

**Given** an existing schema id
**When** a create sends the same id again
**Then** it returns `409`, and the stored schema is not duplicated or overwritten.

### Scenario 6: Update replaces fields and relations

**Given** a schema with three fields and one relation
**When** an update sends two fields and zero relations, keeping the ids of the two
kept fields
**Then** the response has exactly two fields and zero relations, the kept ids survive,
and the removed child rows are gone.

### Scenario 7: Delete is refused while referenced

**Given** `Wallet` has a relation targeting `User`
**When** the author deletes `User`
**Then** the delete returns `409` naming `Wallet` and the relation id, and both schemas
remain unchanged.

### Scenario 8: Delete in dependency order

**Given** the same pair
**When** the author deletes `Wallet`, then `User`
**Then** both delete calls succeed, the schemas list is empty, and no child rows remain.

### Scenario 9: Re-scan preserves schemas

**Given** a project with two schemas and a relation
**When** the project folder is scanned again (`upsert_graph` replaces its function
graph)
**Then** the schemas, fields and relations are byte-for-byte the same, and the function
list reflects the new scan.

### Scenario 10: Remove project cleans schemas

**Given** a project with schemas, fields and relations
**When** the project is forgotten
**Then** no row remains in `schemas`, `schema_fields` or `schema_relations` for that project.

### Scenario 11: Three surfaces agree

**Given** a running desktop or CLI server
**When** a schema is created over HTTP, read over CLI, updated over MCP, then listed
again over HTTP
**Then** all three surfaces report the same ids and values, and the CLI/MCP mutation was forwarded to the live server.

## Simulation Contract

`docs/features/schema-model/simulate.sh` must run against a temporary database and
print `SCHEMA_SIM_OK`. It drives the built `fnscope` binary, the real HTTP routes and
the real MCP stdio loop:

```bash
# 1. create and list
fnscope schema create --path "$TMP/app" --schema @user.json --db "$DB" --json
# → ok:true, schemaId + 4 field ids, list has one schema
fnscope schema create --path "$TMP/app" --schema @wallet.json --db "$DB" --json
# → ok:true, relation targetSchemaId == User id

# 2. stable ids
fnscope schema update --path "$TMP/app" --schema @user-v2.json --db "$DB" --json
# → original ids unchanged, createdAt added

# 3. validation
fnscope schema create --path "$TMP/app" --schema @bad.json --db "$DB"
# → non-zero exit; list still has exactly two schemas

# 4. delete blocked, then allowed
fnscope schema delete ... "$USER_ID"   # → non-zero; stderr names Wallet
fnscope schema delete ... "$WALLET_ID" && fnscope schema delete ... "$USER_ID"
# → both ok:true; list empty

# 5. re-scan survival
fnscope create ... && fnscope schema create ... && fnscope scan "$SAMPLE" --db "$DB"
# → GET /api/scopes/{id}/schemas still returns the created schema

# 6. HTTP statuses
# POST duplicate → 409; PUT unknown → 404; DELETE referenced → 409;
# invalid body → 400; manifest-only scope id → 404

# 7. MCP
# initialize, tools/list includes the four schema tools;
# tools/call create_schema with path; list_schemas with scopeId;
# update_schema; delete_schema blocked → isError:true

# 8. live forwarding
# fnscope mcp --db "$DB" --port 0 writes server.json;
# a separate CLI schema create forwards; the live route shows it; no second listener

# 9. forget cleanup
# forget the project, then count rows in the three tables == 0
```

## Technical Design

### Data Models

Additive to `fnscope-model` (no `FnGraph` change; `schemaVersion` stays `"1.0.0"`):

```rust
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRecord {
    #[serde(default)]
    pub id: String,                       // schemaId; JSON key is "id"
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: Vec<SchemaField>,
    #[serde(default)]
    pub relations: Vec<SchemaRelation>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    #[serde(default)]
    pub id: String,                       // fieldId; JSON key is "id"
    pub name: String,
    #[serde(rename = "fieldType")]
    pub field_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub constraints: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRelation {
    #[serde(default)]
    pub id: String,                       // relationId; JSON key is "id"
    pub kind: String,
    #[serde(rename = "targetSchemaId")]
    pub target_schema_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
```

Methods on `SchemaRecord`: `normalized()`, `ensure_ids()` (generates missing ids once)
and `validate()` (shape rules from the GRILL). Cross-schema target checks live in
`fnscope-store`, because only the store sees the other schemas.
Id rules: trimmed, 1..=128 chars, `[A-Za-z0-9._:-]`; generated ids are `sch_`/`fld_`/
`rel_` plus a lowercase hex suffix. Field names compare case-insensitively after
trimming; schema names are not unique.

### Store

`STORE_SCHEMA_VERSION = 5`. Additive, idempotent tables:

```sql
CREATE TABLE schemas (
  project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  id TEXT NOT NULL,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  description TEXT,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (project_id, id)
);
CREATE TABLE schema_fields (
  project_id INTEGER NOT NULL,
  schema_id TEXT NOT NULL,
  id TEXT NOT NULL,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  field_type TEXT NOT NULL,
  required INTEGER NOT NULL,
  constraints_json TEXT NOT NULL DEFAULT '{}',
  PRIMARY KEY (project_id, schema_id, id)
);
CREATE TABLE schema_relations (
  project_id INTEGER NOT NULL,
  schema_id TEXT NOT NULL,
  id TEXT NOT NULL,
  position INTEGER NOT NULL,
  kind TEXT NOT NULL,
  target_schema_id TEXT NOT NULL,
  label TEXT,
  PRIMARY KEY (project_id, schema_id, id)
);
```

Public operations (all `spawn_blocking`-friendly and transaction-scoped):

```rust
pub enum CreateSchemaOutcome { Created(SchemaRecord), Duplicate }
pub enum DeleteSchemaOutcome { Deleted(SchemaRecord), NotFound, Referenced(Vec<SchemaReferrer>) }
pub struct SchemaReferrer { pub schema_id: String, pub name: String, pub relation_ids: Vec<String> }

impl Store {
    pub fn create_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<CreateSchemaOutcome>;
    pub fn upsert_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<SchemaRecord>;
    pub fn list_schemas(&self, root: &Path) -> Result<Vec<SchemaRecord>>;
    pub fn get_schema(&self, root: &Path, schema_id: &str) -> Result<Option<SchemaRecord>>;
    pub fn delete_schema(&self, root: &Path, schema_id: &str) -> Result<DeleteSchemaOutcome>;
}
```

- `create_schema` stores `position = max(position)+1`; `upsert_schema` keeps the
  existing position and replaces children in the same transaction.
- Relation targets must exist among the project's schema ids (the schema's own id is
  allowed for self-relations). Unknown targets are a validation error.
- `delete_schema` refuses when another schema (not itself) targets it, returning the
  referrers.
- `upsert_graph` is unchanged and touches none of the three tables; `forget` deletes
  `schema_relations`, `schema_fields`, `schemas` explicitly before the project row.

### HTTP API

| Route | Request | Success | Errors |
|---|---|---|---|
| `GET /api/scopes/{id}/schemas` | — | `200 {"ok":true,"schemas":[…]}` | `404` unknown/manifest-only scope, `503` no store |
| `POST /api/scopes/{id}/schemas` | `SchemaRecord` (id optional) | `200 {"ok":true,"schema":…}` | `400` validation, `409` duplicate, `404` scope, `503` |
| `PUT /api/scopes/{id}/schemas/{schemaId}` | `SchemaRecord` (body id optional) | `200 {"ok":true,"schema":…}` | `400` (incl. body/path id mismatch), `404` unknown schema/scope, `503` |
| `DELETE /api/scopes/{id}/schemas/{schemaId}` | — | `200 {"ok":true,"deleted":"<id>"}` | `404` absent, `409` referenced (with `referrers`), `503` |

Handlers resolve the scope exactly like `scoped_blueprint` (reject invalid ids and
manifest-only scopes), clone the project root, and run the store call inside
`tokio::task::spawn_blocking`. After a successful create/update/delete the handler
calls `state.registry.refresh_from_store()`; a refresh failure is `500`. Errors keep
the existing `{"error":"…"}` body; the `409` delete body adds `referrers`.

`400` covers schema validation and the body/path id mismatch. A body the transport
cannot decode is rejected before the handler (`415` without a JSON content type,
`422` for valid JSON that does not match `SchemaRecord`); that is not a schema
validation error.

### CLI

```text
fnscope schema list   --path <DIR> [--db <FILE>] [--json]
fnscope schema create --path <DIR> --schema <JSON|@FILE|-> [--db] [--json]
fnscope schema get    --path <DIR> <SCHEMA_ID> [--db] [--json]
fnscope schema update --path <DIR> --schema <JSON|@FILE|-> [--db] [--json]
fnscope schema delete --path <DIR> <SCHEMA_ID> [--db] [--json]
```

`--path` is canonicalized locally and its deterministic scope id is computed with
`scope_id_for_root`, so the active server is addressed without a new lookup route.
`schema update` requires `schema.id` in the JSON body because it has no separate id
argument.
Mutations and reads try the healthy active server first (`server.json`); a transport
failure or an absent route falls back to the local store and asks the server to
refresh. A 404 on a scope the live server lists is an absent route; a 404 on a scope
it does not list is surfaced. `400`/`404` (schema)/`409` responses are surfaced, never
silently retried. `--schema` reads stdin for `-` and a file for `@file`.

### MCP

Four new tools in `tools/list`, each accepting exactly one of `scopeId` or `path`:

- `list_schemas` → `{schemas:[…]}`
- `create_schema` → `{schema:{…}}` (id optional)
- `update_schema` → `{schema:{…}}` (`schema.id` required)
- `delete_schema` → `{deleted:"<id>"}`

`path` is canonicalized and converted with `scope_id_for_root`; `scopeId` is used as
sent. With an active server the call forwards to the matching route; otherwise it runs
the same store operation locally. Failures stay `isError:true`; existing tools are unchanged.

### Architecture Notes

Model owns shape and local validation. Store owns persistence, ordering, cross-schema
target checks and delete-blocking. Server owns transport, status codes, scope
resolution and registry refresh. CLI and MCP are thin adapters over the server routes
with a local-store fallback; none re-implements validation or SQL. This keeps the
three surfaces from drifting and lets Feature 3 use the HTTP routes without the store.

## Non-Goals

- No Schema Blocks, canvas rendering or drag-and-drop editor — Feature 3.
- No generated TypeScript, SQL, Prisma, ORM models, migrations or API code — later pack.
- No AI gap-check, auto-scan or code verification after generation — later pack.
- No authentication, multi-user sync or remote database — local-first only.
- No schema name uniqueness constraint and no rename cascade; ids are identity.
- No `FnGraph` or `schemaVersion` change, and no workspace version bump or release.

## Out of Scope (Future)

- Schema Blocks, the canvas editor, import from ORM schemas and export to
  SQL/Prisma/TypeScript (Features 3 and later).
- AI suggestions that compare schemas against code, and schema history/versioning.

## References

- `GRILL-schema-model.txt` — locked decisions and sources
- `simulate.sh` — canonical post-impl simulation (the pre-impl preview was reconciled into it)
- `docs/contract/rust-api.md` §18 — additive contract (written with this pack)
- `docs/drift.md` — drift gate
- `crates/fnscope-model/src/lib.rs`, `crates/fnscope-store/src/lib.rs`,
  `crates/fnscope-server/src/lib.rs`, `crates/fnscope-cli/src/`
- `IMPL-schema-model.md` — execution plan (separate doc)
