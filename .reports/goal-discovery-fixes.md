# Goal — discovery fixes (stacked delivery)

Date: 2026-12-28
Base: `main` at `a105fd0`

Discovery confirmed in code:
1. Existing `.agents/goals/GOAL.md` / `.agents/skills/*/SKILL.md` were not adopted on create/open.
2. `list_goals` -> `sync_goal_file` deleted an existing GOAL.md when the store had no active goal.
3. Watchers woke after every clean final including watcher-origin finals, info-only findings
   produced auto-dispatch prompts, and no finding fingerprint braked repeats.
4. Codegen ignores `blueprint.framework`, the Prisma preset database string did not match the
   codegen `== "prisma"` check, and the UI implied framework scaffolding.

Stack items:
1. `fix/adopt-agent-files` — store adoption and ownership markers for goals/skills (D-98).
2. `fix/watcher-loop-guard` — break watcher chains, gate info-only findings, fingerprint brake
   (D-99).
3. `fix/codegen-preset-truthfulness` — Prisma preset detection and framework-neutral UI copy
   (D-100).

Stack #101: PR #99 → PR #100 → PR #102.

## Verification (stack top)

- `cargo fmt --all -- --check`; `cargo test --workspace -- --test-threads=1` → all passed
  (server 520, store 109, parser 185, agent 107, core 54 + 1 integration, enrich 34, model 80,
  CLI 7, desktop 12; doc-tests 0 failed).
- `cargo test -p fnscope-server --lib watchers::tests -- --test-threads=1` → 19 passed;
  `cargo test -p fnscope-server --lib watcher -- --test-threads=1` → 43 passed.
- `npm --prefix ui test` → 234 passed; `npm --prefix ui run check` → `UI_CHECK_OK (224 source files)`;
  `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 618 files, 61 debt entries`;
  `bash scripts/check-culture.sh` → `CULTURE_OK`.
- Drift D-98, D-99, D-100 recorded; contract §17/§21/§46/§53 and feature GRILL/PRD-TRD packs updated.
- Surfaces: WSL CLI rebuilt/reinstalled from stack head; Desktop workflow run `52293154984`
  succeeded; Windows CLI installed from `cli-windows-x64`, Tauri NSIS installer exit 0 and app
  relaunched; `bash scripts/check-surfaces.sh` -> `SURFACES_OK` on UI sources `a1b192ec80d3eac0`;
  temp install artifacts removed.
