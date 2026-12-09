# Ledger — live operator delivery

Each iteration records attempt → why it failed → what changed → next.

## 2026-12-09 — plan rewrite before code

- **Attempt:** the roadmap's four prompts, as supplied.
- **Why it needed a rewrite:** the prompts assumed 35+ MCP schemas reach the assistant, did not
  name the existing REST routes or `App.tsx` handlers, required a function before the assistant
  could act, ignored CSP for Speech Spark, and left the terminal with no callable entry point.
- **What changed:** `docs/features/live-operator/PLAN-live-operator.md` now names the real hooks,
  adds scope-level assistant turns, puts voice behind a same-origin proxy, and specifies a callable
  terminal queue. The four items are a stack, each with its own pack docs.
- **Next:** item 1 (action bus) implementation and gate.
