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
