# VERIFY — schema-scanning (code-level schema extraction & links)

Status: Pass
Date: 2026-12-09
Pack: schema-scanning
Contract: `docs/contract/rust-api.md` §22
Simulation: `simulate.sh`

## Gate evidence

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `cargo test --workspace` | **490 passed, 0 failed** |
| UI helper tests | `npm --prefix ui test` | **71 passed** |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (111 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Simulation | `CARGO_BUILD_JOBS=1 bash docs/features/schema-scanning/simulate.sh` | `SCHEMA_SCANNING_SIM_OK` |

## Scenario evidence

1. **TypeScript** — `Account` (3 fields, optional `displayName`) appears with
   `origin: scanned` and `sourceFile: src/models.ts` (sim step 2).
2. **Prisma** — `User` and `Wallet` extracted; `Wallet.owner → User` relation resolved by
   model name (sim step 3).
3. **SQL** — `users` and `orders` tables extracted; `orders.user_id → users` FK retained.
4. **Python** — `Payment` from a Pydantic `BaseModel`.
5. **Go / Rust** — `Order` struct and `Ledger` struct extracted with source field types.
6. **Noise** — one-field/private helper types are skipped by the parser tests.
7. **Authored protection** — `sch_authored` created through the API with `unique` + `min: 3`
   is byte-identical after a second scan (sim step 4; browser inspector still shows both
   pills).
8. **Scanned merge** — store tests cover id/constraint/relation-id preservation, added and
   removed fields, and an idempotent second scan.
9. **Layout** — no store write touches positions; UI state untouched.
10. **Links** — `chargeWallet` → `Wallet` READS appears in `schema links`, the 1-Hop function
    panel ("Schemas touched") and the schema panel ("Linked functions") (sim step 3; browser).
11. **Graph stability** — `GET fn-graph.json` still reports `schemaVersion: "1.0.0"`
    (sim step 6).
12. **Parity** — HTTP `schema-links`, CLI `schema links`, MCP `list_schema_links` return the
    same rows; schemas carry `origin`/`sourceFile` (sim steps 2, 6, 7).
13. **UI** — Node shows 9 scanned/authored schemas; function and schema views show link
    chips; zero console errors (browser).
14. **Synced** — the `fnscope:generated` Rust file is `origin: synced` (sim step 2).

## Counts

- UI source files: 109 → 111.
- UI helper tests: 64 → 71.
- Rust tests: 474 → 490.

## Screenshots

`.reports/schema-scanning/scanned-schemas.png` — nine schemas from six formats on Node.
`.reports/schema-scanning/linked-functions.png` — 1-Hop schema with the linked `chargeWallet` READS.
`.reports/schema-scanning/authored-protected.png` — authored `min: 3` + `unique` pills after rescans.
