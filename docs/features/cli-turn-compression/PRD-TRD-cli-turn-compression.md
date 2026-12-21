# PRD-TRD - CLI turn compression

Pack: `cli-turn-compression`
Route: feature-pipeline
GRILL: `docs/features/cli-turn-compression/GRILL-cli-turn-compression.txt`
Contract: no HTTP change; `docs/contract/rust-api.md` is untouched.

## Outcome

A standard CLI blueprint turn stops paying for sequential discovery: one state read, one
batched call chain, no trailing read-backs, and no mandatory skill-load turn.

## 1. `fnscope tool batch`

- New subcommand under `fnscope tool`: `fnscope tool batch --json '<array>' | --json - | --file <path>`.
- Input is a non-empty JSON array of steps `{ "as"?: string, "tool": string, "args"?: object }`.
- Steps run in order through `POST /api/scopes/{id}/agent/tools/call` with the same
  `mode`/`access` as `tool call` (plan-mode 403 and access validation are unchanged).
- Alias binding: a successful step's `data` is bound to its `as` name. Later arguments
  interpolate `$alias.path`:
  - whole-string refs keep the resolved JSON type (string, number, object, array),
  - dotted paths walk objects and numeric array indices,
  - an alias that is not bound stays a literal (`$schema` is untouched),
  - a bound alias with a missing path is an error listing the available keys,
  - duplicate aliases are rejected.
- Output: one compact line per executed step (`[i/n] tool ok <summary> (as alias)` or
  `[i/n] tool FAILED: <message>`); the first failure stops the batch with a non-zero exit.

## 2. `fnscope snapshot`

- New top-level command: `fnscope snapshot --path <DIR> [--db <FILE>] [--json]`.
- One store read returning:
  - active goal id, title, revision, a 400-char intent preview and an INCOMPLETE marker when
    clipped,
  - active skill id and name,
  - every schema id/name/field/relation count,
  - every draft id/name/kind/input/step/edge count,
  - every plan id/title/patch count.
- Text is one line per record; `--json` prints one compact JSON object with the same data.

## 3. Guidance

- The CLI fast path is: `fnscope snapshot`; `fnscope tool describe <name...>`;
  `fnscope tool batch` for ordered calls with `$alias` binding; `fnscope tool call` for one-offs.
- Chain independent reads with `&&`.
- Successful mutations confirm persisted ids and counts: do not call `get*` to re-verify
  unless recovering from an error.
- `fnscope-cli` is loaded only for advanced flows (Windows quoting, annotations/change
  blueprints, recovery); the standard blueprint path does not need it.
- Total CLI system prompt stays at or under 6,800 chars with zero MCP terms.
- The `fnscope-cli` cookbook leads with snapshot/describe/batch and stays at or under 4,500 chars.

## Tests

- Batch parsing (array, tool required, duplicate aliases, object args), interpolation
  (nested objects/arrays, type preservation, literals, missing path, array index), input
  sources, and a live server chain (schema -> draft -> edge with `$refs`) plus stop-on-error.
- Snapshot body and text from a real store (goal, schema, draft, plan, INCOMPLETE preview).
- Guidance budget, required lines, no verbatim cookbook duplication.
