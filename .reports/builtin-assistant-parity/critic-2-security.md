# Critic 2 - accounting, tooling and security audit

Worktree: `feature-builtin-assistant-parity` · audited HEAD `914777b` on
`feature/builtin-parity-permission-hardening` (W5 hardening stacked on W4 `e3ed637`; the job
named the W4 branch, the worktree has moved). Read-only audit; probes live in `/tmp/fnscope-probe`.
Contract read: `docs/contract/rust-api.md` §50 (2811-2865), §54 (3046-3127), §35 permissions
(~1931).

## Verdict

No P0 at this HEAD. W5 did close the two plan-mode holes that were real on `e3ed637`:
`task` -> build child and default-live `workspace.invokeFn` are now denied by
`ServerPermission::plan` (`crates/fnscope-server/src/agent/permission.rs:157-184`), and the
4 agent + 9 server permission tests pass. The remaining risk is that the new destructive-shell
guard is a best-effort text heuristic and `terminal.send` is outside it.

## P1

### P1-1 The destructive-shell guard is bypassable (W5)

`fnscope_agent::destructive_shell` (`crates/fnscope-agent/src/permission.rs:152-215`) splits on
`; | & \n`, classifies one segment, and only understands a short list of POSIX programs.
`ServerPermission::check` (`crates/fnscope-server/src/agent/permission.rs:206-229`) calls it before
anything else, and in full access it is the only barrier (`Policy::full`,
`crates/fnscope-agent/src/permission.rs:59-65`, still allows `rm -fr /`).

Probe output (`/tmp/fnscope-probe`, linked against this worktree) - all `false` (not destructive):

```
bash -lc 'rm -rf /'     env rm -rf /          nohup rm -rf /
timeout 5 rm -rf /      echo $(rm -rf /)      echo `rm -rf /`
eval 'rm -rf /'        su -c 'rm -rf /'       python3 -c 'import shutil; shutil.rmtree("/")'
find / -delete         echo x > /etc/passwd  chmod -R 000 /
mv /etc /tmp           Remove-Item -Recurse -Force <drive>:\   rd /s /q <drive>:\
```

The Windows cases matter because the PTY default shell on Windows is `powershell.exe`
(`crates/fnscope-server/src/terminal/session.rs:589-599`); the guard only models POSIX commands.
The command is executed by `sh -lc` (POSIX) or PowerShell (`session.rs:543-566`), so shell
expansion and quoting tricks (`r''m`, `\rm`) also run while the parser sees a different word.

### P1-2 `terminal.send` is never inspected by the guard

The guard reads `call.args["command"]` (`server permission.rs:206-217`), but the advertised
`terminal.send` payload is `{sessionId, input}` (`crates/fnscope-server/src/agent/catalog.rs:817-827`)
and the browser writes `input` verbatim to the PTY (`ui/src/terminal/agent.ts:153-171`). The
resource also falls back to `*` (`permission.rs:271-280`). Probe: `Policy::full` returns `Allow`
for `terminal.send` with `rm -rf /`; in build/full access the model can open a shell and type the
command with no deny and no prompt. The plan policy does deny `terminal.send`, so this is a
build/full hole, not a plan hole.

### P1-3 The MCP bridge dispatches with `AllowAll`

`crates/fnscope-server/src/agent/mcp_bridge.rs:57-71` always builds a build-mode registry and
`:138` uses `AllowAll` as the gate, so `terminal.run` over `POST /api/scopes/{id}/agent/tools/call`
or MCP JSON-RPC has neither `destructive_shell` nor an access check. The REST route's plan check
only rejects `tool_is_mutating` names (`crates/fnscope-server/src/lib.rs:2350-2418`,
`crates/fnscope-server/src/agent/opencode.rs:1638-1660`), which excludes `workspace.invokeFn`
(live code) and `terminal.send`. The same `rm -rf /` denied in the built-in loop is allowed here.

### P1-4 `rm` target classification misses paths that resolve outside the root

`rm_is_destructive` (`crates/fnscope-agent/src/permission.rs:190-215`) only checks literal
prefixes of the target. Probe: `rm -rf sub/../../etc` and `rm -rf ./../../home` are `false`.
The PTY cwd is the project root (`crates/fnscope-server/src/agent/tools/terminal.rs:130-137`) and
there is no filesystem sandbox around it, so a recursive delete can leave the project.

## P2

### P2-1 `upsertDraft` silently deletes wired edges when `edges` is omitted

`Store::upsert_draft` deletes every `fn_schema_edges` row for the fn and reinserts only the
payload's edges (`crates/fnscope-store/src/lib.rs:2623-2629`); the HTTP PUT does the same
(`crates/fnscope-server/src/lib.rs:2041,2099`). The tool echo only reports
`edgeCount = saved.edges.len()` (`crates/fnscope-server/src/agent/tools/blueprint.rs:111-139`) -
no dropped count or warning. Probe against this worktree: created with 1 edge, upserted without
`edges`, echo `edgeCount 0`, reload 0 edges. It is contract-intended full replacement (§35,
D-22), but the loss is silent.

### P2-2 Streamed usage merge can overcount the derived buckets

`openai_usage` stores `input = prompt - cached` and `output = completion - reasoning`
(`crates/fnscope-server/src/assistant.rs:1829-1830`), then `merge_frame_usage` takes a field-wise
max of those already-derived values (`assistant.rs:1848-1873`). If a later frame re-splits the
same prompt (`cached` 0 -> 800), the max keeps `input 1000` and `cached 800`: the buckets sum to
1800 for a 1000-token prompt. The provider `total_tokens` is kept verbatim
(`assistant.rs:1831-1834`), so the hover title can show buckets summing past "total processed".
Only reproducible when a provider sends more than one usage frame with a changing split; the
single final usage frame (the common case) is correct.

### P2-3 Cache-prefix stability: every volatile byte

Within a turn the system bytes are constant: `FenceModel.system` is set once
(`crates/fnscope-server/src/agent/run/mod.rs:275`) and only read (`agent/model.rs:22,80,104`).
What changes per step is the user prompt: the `"Callable now: ..."` list grows after
`tools.discover` (`agent/model.rs:172-176`; `controller/mod.rs:536-548`), the transcript grows
(`agent/model.rs:217`), and an image is attached to the next step once (`model.rs:133-158`).

Between turns the system is rebuilt as `assistant::system_prompt()` (a constant) + `"\n\n"` +
rendered culture (`crates/fnscope-server/src/assistant_memory.rs:336-347`). Every successful turn
rewrites culture from all messages (`crates/fnscope-server/src/lib.rs:3616-3650`), so the volatile
bytes are: the `Summary:` line (LLM compaction, `lib.rs:3634-3649`), the `Entities:` /
`Errors:` lists (appended, oldest dropped at cap), the `Directives:` bullets, the `Turns:` block
(newest-first: a new `m{seq}: {summary}` is inserted at the top, shifting every following byte;
only 12 render, `assistant_memory.rs:527-536`), the `…N older turn(s) omitted` and
`…N older culture entry/entries omitted` counters, and the U+2026 clipping when the system budget
trims entries (`assistant_memory.rs:461-499,587-602`). The hot-window history also slides
(`assistant_memory.rs:350-384`). Effect: cross-turn prefix caching only covers the static head;
within a turn the prefix is stable.

### P2-4 The UI title fixture is not a valid stored usage object

`ui/scripts/test-lib.mjs:1030-1037` passes `input 1200, cached 800, output 340, reasoning 0,
total 1540`, but 1200+800+340 = 2340. The server stores `input 400` for that raw pair, so this
fixture cannot guard the disjoint-bucket invariant (it would pass even if `cached` were never
subtracted). The other fixtures (1013-1016, 1025-1028) are internally consistent. The reply-meta
test passes when run alone (1 pass, 189 skipped).

### P2-5 Access normalization fails open (latent)

`ServerPermission::for_session` maps every access string that is not exactly `limited` to
`full` (`crates/fnscope-server/src/agent/permission.rs:115-120`). HTTP callers currently
reject unknown values (`lib.rs:2370-2378`, `lib.rs:2971-2980`), so it is not reachable today,
but an internal caller or a future route that skips validation gets full access.

### P2-6 All-zero usage is hidden, and the provider total need not equal the buckets

`AssistantUsage::is_empty` treats a genuine all-zero report as nothing
(`crates/fnscope-server/src/assistant.rs:1374-1383`), so a local model that reports zeros renders
no metadata. The stored `total_tokens` is the provider total when present, so it can disagree
with the bucket sum if a provider counts a bucket outside `prompt + completion`.

## Verified accounting (item 1)

`cargo test -p fnscope-server --lib -- assistant::tests::openai_usage`: 2 passed
(`..._reads_provider_totals_and_detail_subsets`, `..._normalizes_inclusive_subsets_to_disjoint_buckets`).
For prompt 1200 / cached 800 / completion 340 / reasoning 120: input 400, cached 800, output 220,
reasoning 120, total 1540 (both the explicit provider total and the fallback), and
400+800+220+120 = 1540, so the buckets are disjoint and reconcile. The UI headline for that
stored object is `400 in · 800 cached · 220 out`; the hover title adds
`reasoning 120 · total processed 1,540` (`ui/src/assistant/replyMeta.ts:46-66,80-95`).

## Tests run

- `cargo test -p fnscope-server --lib -- assistant::tests::openai_usage` - 2 passed.
- `cargo test -p fnscope-agent --lib -- permission` - 4 passed.
- `cargo test -p fnscope-server --lib -- agent::permission` - 9 passed.
- `node --test --test-name-pattern 'reply metadata' ui/scripts/test-lib.mjs` - 1 passed, 189 skipped.
- `/tmp/fnscope-probe` (path deps on this worktree): permission matrix and store upsert probe,
  outputs quoted above.
