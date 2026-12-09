# VERIFY — blueprint-gap-checker (Feature 5)

Status: Pass
Date: 2026-12-09
Pack: blueprint-gap-checker
Contract: `docs/contract/rust-api.md` §20
Simulation: `simulate.sh`

## Gate evidence

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean |
| Rust tests | `cargo test --workspace` | **460 passed, 0 failed** |
| UI helper tests | `npm --prefix ui test` | **52 passed** |
| UI source check | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (102 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Simulation | `bash docs/features/blueprint-gap-checker/simulate.sh` | `BLUEPRINT_CHECK_SIM_OK` |

## Scenario evidence

1. **Snapshot** — store test builds blueprint + two schemas + one draft and keeps creation
   order; an empty project returns zero findings.
2. **Determinism** — the core test runs the same snapshot twice and compares the full
   finding lists; ordering is severity, target, rule.
3. **Money float** — seeded `Wallet.balance: float` yields `money_as_float` with a patch whose
   body is the complete schema and whose field type is `integer` (sim step 2/3).
4. **Missing error branch** — the wired draft with no errors yields
   `mutation_without_error_branch`; the patch body appends `UnexpectedError` and keeps every
   input/step/edge id (sim step 4).
5. **Transaction hint** — two write steps and no transaction wording yield
   `multi_mutation_transaction` on the second step.
6. **Unknown target / duplicate edge** — core tests assert both; the store prevents unknown
   targets in normal writes, so the rule guards imported or damaged data.
7. **Read-only HTTP** — `POST /api/scopes/{id}/blueprint/check` returned `200` twice with the
   same body; an unknown scope returned `404` (sim step 5). No write route is called.
8. **Patch application** — applying both patches through `schema update`/`draft update`
   cleared their findings on the next check (sim steps 3–4).
9. **CLI** — `fnscope check --path --json` printed the findings; the human format is
   `severity rule kind:id message` plus `N findings`.
10. **MCP** — `check_blueprint` returned the JSON body on stdio; the sim asserts a remaining
    rule after the patches (step 6).
11. **UI** — **Inspect Blueprint** lists `0 errors · 3 warnings · 1 info`, shows the rule,
    target and message, and offers Apply Fix on the two patched findings. The dock opens on a
    zero-function project and disables the chat composer (D-25).
12. **Badges** — `data-blueprint-badge` appears on the Wallet schema and the draft card and
    recomputes after each fix (`warning` → `info` on Wallet).

## Browser checklist

- Assistant opens on a schema/draft-only project. **Pass**
- Inspect Blueprint returns the seeded findings. **Pass**
- Apply Fix on `money_as_float` changes `Wallet.balance` to `integer` and clears the row. **Pass**
- Apply Fix on `mutation_without_error_branch` appends `UnexpectedError` and clears the row. **Pass**
- Summary drops `3 warnings` → `1 warning`; badges update. **Pass**
- Zero JavaScript console errors. **Pass**

## Counts

- UI source files: 101 → 102.
- Rust tests: 440 → 460.
- UI helper tests: 47 → 52.
- Rules: 9.

## Screenshots

`.reports/blueprint-gap-checker/findings.png` — panel with the three warnings and Apply Fix.
`.reports/blueprint-gap-checker/after-apply.png` — post-fix summary and remaining findings.
