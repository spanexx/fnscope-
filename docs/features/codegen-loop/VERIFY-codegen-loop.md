# VERIFY — codegen-loop (Feature 6)

Status: Pass
Date: 2026-12-09
Pack: codegen-loop
Contract: `docs/contract/rust-api.md` §21
Simulation: `simulate.sh`

## Gate evidence

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `cargo test --workspace` | **474 passed, 0 failed** |
| UI helper tests | `npm --prefix ui test` | **57 passed** |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (104 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Simulation | `bash docs/features/codegen-loop/simulate.sh` | `CODEGEN_SIM_OK` |

## Scenario evidence

1. **Plan** — the dry run listed `src/models.ts`/`prisma/schema.prisma` and
   `src/checkout-module/post-checkout.ts` as `created` with diffs, and wrote nothing
   (sim step 2; browser plan dialog).
2. **Containment** — core tests reject absolute paths, `..` and a symlinked directory that
   escapes the root.
3. **Ownership** — an existing generated file is `updated`; a hand-written file without the
   marker is `blocked` and left untouched (sim step 5; browser blocked warning).
4. **Atomic apply** — the apply wrote marked files; a second apply reported `unchanged`
   (sim steps 3–4).
5. **Framework mapping** — TypeScript + Prisma produced `prisma/schema.prisma`; Python,
   Rust, Go and the fallback have their own core tests.
6. **Stable continuity** — the generated file contains `fnscope:fn=<draft id>` and step
   comments; the plan links `fnId → file/symbol` (sim step 3).
7. **Auto-scan** — after the HTTP apply, `GET fn-graph.json` contained the generated
   `postCheckout` function; the browser showed 1 function and a scanned FN block.
8. **HTTP dry run** — `{"dryRun":true}` returned the plan and left the graph unchanged;
   apply returned 200; unknown scope returned 404 (sim step 6).
9. **Status codes** — route tests cover 400/404/409/503.
10. **CLI** — `fnscope generate --dry-run/--overwrite --json` printed the plan; the human
    output lists action/path/bytes.
11. **MCP** — `generate_code` returned the plan on stdio (sim step 7).
12. **UI** — **Generate Code** opened the plan dialog (2 created, diffs); Confirm wrote both
    files, the toast said "Generated 2 files", the draft gained `GENERATED` and the scanned
    `postCheckout()` block appeared.
13. **No installs** — the dialog footer states "No packages are installed"; no package
    manager is invoked anywhere in the flow.

## Browser checklist

- Generate Code dry run shows summary, per-file action/path/bytes/diff. **Pass**
- Confirm writes, scans, closes, and shows the generated function. **Pass**
- Draft card shows `GENERATED`. **Pass**
- A hand-edited file shows `BLOCKED`; the overwrite checkbox re-plans to `UPDATED` and
  applies. **Pass**
- Zero JavaScript console errors. **Pass**

## Counts

- UI source files: 102 → 104.
- Rust tests: 460 → 474.
- UI helper tests: 52 → 57.

## Screenshots

`.reports/codegen-loop/plan-dialog.png` — dry-run plan with diffs.
`.reports/codegen-loop/blocked-warning.png` — blocked file + overwrite consent.
`.reports/codegen-loop/generated-canvas.png` — scanned function, GENERATED chip, schema wire.
