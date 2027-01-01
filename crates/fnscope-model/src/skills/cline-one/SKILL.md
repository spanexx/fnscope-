---
name: cline-one
description: Delegate one-shot tasks to Cline CLI as a subagent.
---

# cline-one — Cline as a one-shot subagent

## When to use
- You (the orchestrator) need Cline to do a single task and return its answer.
- Any task that benefits from Cline's native model (`deepseek/deepseek-v4-flash`),
  not the OpenCode free shim path.
- Cline is **stateless per invocation** — no session resume, no `--id`.

## Command

```bash
cline-one <any prompt words, no quoting needed>
cline-one --model cline/deepseek-v4-flash "explicit quoted prompt"
cline-one --timeout 300 review the diff in src/
```

- `--model` defaults to `deepseek/deepseek-v4-flash` (must be `provider/model`
  format — e.g. `cline/deepseek-v4-flash` or `deepseek/deepseek-v4-flash`).
- `--timeout` defaults to 900s.
- Prompt words are joined with spaces, so no shell quoting needed.

## Output / log contract (for the orchestrator)
- **stdout**: Cline's final answer (plus its thinking block when present).
- **stderr**: `[cline-one] streaming output to /tmp/cline-one-<timestamp>.log`
- **Report file**: the subagent writes its findings to
  `./.cline-one-reports/<date>-<slug>.md` **relative to the cwd it runs in**
  (never absolute). After every run, `cline-one` appends a tail-summary
  block and a transcript pointer to that same file, so the report is the
  single place to read:
  1. the agent's findings (Summary / Findings / Impact estimate)
  2. `## Agent summary (tail of streamed log)` — last 50 lines of the
     `/tmp` log, ANSI-stripped (the agent's final message lives there)
  3. `## Transcript` — one-line pointer to the full raw log:
     `Full streamed transcript (raw, with tool output): /tmp/cline-one-<ts>.log`

The raw `/tmp` log is never pasted wholesale — the report stays readable.

```bash
# after a run, read the newest report (findings + tail summary) in one file
ls -t .cline-one-reports/*.md | head -1 | xargs cat

# full raw transcript (tool output, thinking blocks), if needed
ls -t /tmp/cline-one-*.log | head -1 | xargs cat
```

If the cwd has no `.cline-one-reports/`, the transcript stays only in
`/tmp/cline-one-<timestamp>.log` and `cline-one` says so on stderr.

## Exit codes
- `0` — completed (answer on stdout)
- `127` — `cline` not found on PATH
- `124` — timed out (Cline exceeded `--timeout`)

## agent-notify hook (auto-publish)
Every SUBSTANTIVE run (a NEW report .md appeared in `.cline-one-reports/`
during the run) automatically publishes job events to the agent-notify hub:
- `agent-notify create <slug> --title "<first 60 chars of prompt>" --as cline-one`
- `agent-notify sub <slug> --as hermes` + `--as victor` (auto-subscribe)
- `agent-notify done <slug> --outcome success|fail --result <report path> --as cline-one`

Trivial runs (no new report file) stay silent. Use `--dry-run` to preview
the publish steps without running cline or touching the hub:
`cline-one --dry-run "audit ..."`. Agent-notify pokes queue in the outbox;
deliver later with `agent-notify drain` (or `--dry-run` to preview pokes
without invoking agent mouths — Cline rate limits burn on real delivery).

## Pitfalls
- Cline CLI rejects bare single-word prompts ("unquoted prompt") — `cline-one`
  joins words so this never happens; still, never pass a prompt with unbalanced
  quotes.
- Every call is a fresh Cline session — don't expect context carry-over
  between calls. Include all needed context in the prompt.
- The cline shim (HTTP, ports 8787/8788) is **not** used by this tool; the
  OpenCode free shim (8787) remains the free-model path for Hermes itself.

## Verification
After a run, confirm the log file exists and shows Cline's response before
reporting the task done to the user.