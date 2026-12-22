# Critic 2 - W7 accounting, tooling and security audit

Worktree `feature-builtin-assistant-parity` (read-only), branch `feature/builtin-parity-provider-wire`.
HEAD moved during the audit (`d9ba873` -> `7afea49`); findings are against the tree at `7afea49`,
W7 range `feature/builtin-parity-turn-state..HEAD`. Probes in `/tmp/w7-critic` only. Contract §50/§54.

## Verdict

No P0 in the W7 diff: accounting reconciles, `reasoning_effort` reaches every body, plan mode still
denies live/mutating calls. Inherited risk: the shell guard is best-effort and the MCP bridge bypasses plan mode.

## P1 (inherited - not touched by the W7 diff)

### P1-1 `destructive_shell` is bypassable by wrappers, interpreters and Windows shells

Guard `crates/fnscope-agent/src/permission.rs:153-164,205-237,241-266`, enforced at
`crates/fnscope-server/src/agent/permission.rs:206-223`. Runtime probe compiled with `rustc` against
the worktree's actual `permission.rs` (`#[path]`, no worktree writes): CAUGHT `bash -lc 'rm -rf /'`,
`env FOO=1 rm -rf /`, `echo $(rm -rf /)`, `rm -rf sub/../../etc`; bypass
`nohup|timeout 5|command|nice|setsid|su -c|busybox rm -rf /`, `env -i rm -rf /`, `xargs -0 rm -rf /`,
`python3|perl|node -e ...`, `find / -delete`, `chmod -R 000 /`, `mv /etc /tmp`, `echo x > /etc/passwd`,
`truncate -s 0 /etc/passwd`, `r''m -rf /`, `\rm -rf /`, `cd / && rm -rf etc`,
`Remove-Item -Recurse -Force C:\`, `rd /s /q C:\`, `del /f /s /q C:\`. The PTY default shell on
Windows is `powershell.exe` (`terminal/session.rs:589-599`) and only POSIX is modelled. Why P1: in
full access `Policy::full` allows everything except literal `rm -rf *` / `sudo *`
(`permission.rs:59-65`), so this guard is the only barrier there.

### P1-2 `terminal.send` is guarded per fragment and its remembered rule is tool-wide

The guard now reads `args["input"]` (`server permission.rs:209-219`), so a destructive input alone
is denied. But a command is assembled across sends (`rm -rf ` then `/\n`), and `resource()` /
`pattern_for()` still read `args["command"]` (`:277-286`, `:302-335`), which `terminal.send` never
carries: one "Always" stores `"*"` and silently allows every later send.

### P1-3 The MCP/HTTP bridge dispatches with `AllowAll` in a build-mode registry

`mcp_bridge.rs:57-70` builds with `"build"`, `:138` uses `AllowAll`. The REST plan check only rejects
`tool_is_mutating` (`lib.rs:2385-2398`), which omits `workspace.invokeFn` and `terminal.send`
(`opencode.rs:1638-1661`), and the JSON-RPC MCP route (`lib.rs:2426-2468`) has no mode check: plan
mode can run live code and an unguarded destructive shell through the bridge. Inherited hole.

## P2

### P2-1 Cache: remaining volatile bytes in the per-step prompt

Order at `agent/model.rs:186-218`: context `:214`, rules `:178-185`, capability directory `:167-171`,
fixed instructions (1,968 chars ~= 547 tokens, measured), `Callable now` `:213`, conversation `:217`.
Remaining volatile bytes: the `active` list on `tools.discover` (`controller/mod.rs:444,540-548`);
the conversation tail (append-only, cache-friendly); the task block at the tail
(`controller/tasks.rs:45-64`); the one-step image attach (`model.rs:77,133-158`); `clip_keep_tail` at
240k chars (`model.rs:275-290`), which shifts the whole prefix once exceeded; mode/rules only if the
mode changed mid-turn (it does not); context/history are fixed per turn (`agent/run/mod.rs:275`).
From `agent_events` (payload chars / 3.6): 2 discovers, at ~2.2k and ~22.5k transcript tokens. Since
`Callable now` precedes the conversation, each discover invalidates it: ~24.7k tokens, ~5.5% of the
450,114 prompt tokens re-read; the W7 move itself retains only ~547 tokens per discover (~0.24%).
Recommendation: move the callable list after the conversation (or drop it - the tools array carries
the schemas). Caveat: if the provider keys the cache on the tools array, a discover invalidates anyway.

### P2-2 Request time is unbounded and Stop cannot interrupt it

`assistant.rs:1315-1320` removes `timeout_global` (connect/resolve 10 s, per read 300 s). The
controller has no wall-clock deadline (`controller/mod.rs:184-214`) and the blocking `ureq` call
cannot see `CancelToken`; a provider trickling keep-alives can hold a turn open indefinitely and
Stop cannot seal it. A large global cap or a cancel-aware read restores a bound.

### P2-3 `reasoning_effort` is forwarded verbatim and the test misses the wiring

`apply_model_options` (`assistant.rs:1344-1349`) sends the saved variant as-is (`ai.json`: `"max"`).
Correct for the OpenCode gateway, but `max` is not an OpenAI-standard effort and another
OpenAI-compatible `baseUrl` may answer 400 (non-retryable). The new test (`assistant.rs:2599-2613`)
only calls the helper on an empty object; no test asserts the stream/tools bodies carry it, so
deleting the call sites at `:1474`, `:1531`, `:1702` stays green.

### P2-4 The UI title fixture is not a valid stored usage object

`ui/scripts/test-lib.mjs:1034-1036`: input 1200 + cached 800 + output 340 = 2340 against total 1540
(the server stores input 400 for that raw pair), so it passes even if normalization regresses.

### P2-5 The retained log cannot back the new logging claims

`grep -c 'assistant stream' /home/spanexx/parity-logs/server-4310-run.log` = 0, and the evidence run
(2026-12-21T07:47) predates `d9ba873` (08:44) and `7afea49` (2026-12-22). The per-stream log line
(`assistant.rs:2025-2040`) and guarded fallback (`:1592-1611`) are code-verified only. The DB keeps
turn totals, not per-step usage, so cache effects cannot be measured from it.

## Verified item 1 - usage honesty

DB `assistant_messages` seq 2: `{"inputTokens":51394,"outputTokens":11451,"reasoningTokens":27153,
"cachedTokens":398720,"totalTokens":488718}`, `duration_ms` 473,264 (matches the job).
51,394 + 398,720 + 11,451 + 27,153 = 488,718 = total, exact. Raw convention: prompt 450,114 =
input + cached; completion 38,604 = output + reasoning; total 488,718 - the disjoint buckets
reconcile with the raw provider split. UI `replyMeta.ts:46-66` renders `51.4k in · 399k cached ·
11.5k out` - separate parts, no sum, no subset twice; title `:80-95` adds
`reasoning 27,153 · total processed 488,718`. `merge_frame_usage` (`assistant.rs:1898-1927`)
re-derives from raw counters, closing the W6 overcount (provider total vs fallback is not stored).

## Verified item 2 - reasoning effort

`with_thinking` is wired in `load_ai_runtime` (`lib.rs:202-208`) for every construction path
(`:150`, `:2843`, `:6326`, `:6374`). `apply_model_options` sets `reasoning_effort` or `temperature`,
never both (`assistant.rs:1344-1349`); all three body builders call it (`:1474`, `:1531`, `:1702`),
and `:1346` is the only remaining `temperature` literal. Gate-binary test
`reasoning_effort_replaces_temperature_when_a_thinking_variant_is_saved` passed.

## Verified item 5 - permissions

`ServerPermission::plan` (`agent/permission.rs:157-184`): `task` Deny; `workspace.invokeFn` Allow
only when `live == false`; `flow.run` Allow only when every step is plan-safe (`:188-203` - empty
tool, `fnId` shorthand, `task`, `flow.run`, live invoke all denied). The W7 diff touches no
permission file; 9 `agent::permission` tests pass on the gate binary, including
`plan_mode_cannot_run_live_code_or_delegate_to_a_build_child` (`:511-540`); see P1-3 for the bridge.

## Tests run

- Prebuilt W7 gate binary `target/debug/deps/fnscope_server-6dade79b1df71c10` (built 08:57 after
  `d9ba873`; `git diff d9ba873..HEAD` shows no change to permission.rs or the reasoning/body code):
  `agent::permission` 9 passed; `assistant::tests::reasoning_effort...` 1 passed;
  `assistant::tests::openai_usage...` 2 passed.
- `rustc` probe of `permission.rs` (27 commands, P1-1); `python3` probes over `fnscope.db`.
