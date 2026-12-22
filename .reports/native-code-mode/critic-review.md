# Native Code Mode - independent critic review

**Worktree:** `feature-native-code-mode` | **Range:** `cf2aeb9..06c8a4e` | **Lens:** read-only critic
**Verdict:** CONDITIONAL - keep it opt-in. The token win is real, but Code Mode is not isolated enough to default, and the 3-6 step target is missed.
No P0 exists on the default (MCP) path. Two P1 security findings would be P0 if Code Mode became the default.

## Findings

### P1 - real bug or security on the Code Mode path

1. **The script can kill the host server.** `code_mode.rs:616` embeds model code where the global `process` is reachable; Node's permission model does not gate `process.kill` (verified on Node v20.20.2 with `--experimental-permission`: `kill allowed`, `net function`, while `child_process` and outside-`fs` were `ERR_ACCESS_DENIED`). `process.ppid` is the fnscope server, so one line kills it.
   **Fix:** run the child in a container/PID namespace (`runner/sandbox.rs` exists); at minimum replace `globalThis.process`/`global` with a safe proxy (no `kill`, `exit`, `binding`, `dlopen`) and shadow `process` lexically before user code - defense in depth, not a boundary.
2. **Network access defeats the permission gate.** `code_mode.rs:12-15` admits sockets, `code_mode.rs:154-170` never uses the sandbox lane (A-CM6), and the loopback API is unauthenticated (`lib.rs:2397-2425`). A plan-mode script can `fetch` `/api/scopes`, then POST `code.run` with `mode:"build"` (or hit legacy mutation routes); it can also exfiltrate data it read.
   **Fix:** use the existing sandbox with `--network=none` when available; otherwise require a per-server bearer token the script cannot read and refuse mode/access elevation from inside a code run.
3. **Limited access is lost over the MCP route.** `lib.rs:2317-2334` sets `access: "full"` because access is not persisted, and `mcp_bridge.rs:219-230` falls back to it; a limited OpenCode turn's script runs nested calls as full.
   **Fix:** persist access on the agent scope row or carry it in the MCP request/header, and fail closed to `limited` when unknown on the code path.
4. **No memory cap.** `code_mode.rs:154-170` spawns Node with no `--max-old-space-size` and no job/memory limit, although A-CM10 requires one.
   **Fix:** pass `--max-old-space-size=<mb>` from a `CodeLimits` value and attach the Windows job cap pattern from `runner/exec.rs:32`.
5. **Cancel does not kill the process tree.** `code_mode.rs:284` calls `child.kill()` on the direct child only; A-CM7 and PRD scenario 6 require the tree.
   **Fix:** `command.process_group(0)` plus group kill on Unix and a Windows job (both already exist in `runner/exec.rs:211-249`), or route through a bounded interactive runner.
6. **Rescan batching is not implemented, and script writes lose the GraphChanged event.** `code_mode.rs:850-855` skips the CodeSync rescan when `data.rescan == true`, but `write_file`/`patch_file`/`generateCode` rescan on every call (`filesystem.rs:496`, `filesystem.rs:581`, `workspace.rs:168-208`) and only `RescanCoordinator` publishes (`rescan.rs:213-215`). A script with N writes pays N scans and may leave the UI stale; PRD scenario 7 / A-CM8 are not met.
   **Fix:** suppress per-call rescans inside Code Mode (flag or coordinator-backed store) and run exactly one `RescanCoordinator::rescan` at script end after any fs mutation; at minimum always run that one coordinator rescan (its fingerprint makes a clean tree a no-op) so `GraphChanged` fires.
7. **No fail-closed `permission_unavailable`.** `code_mode.rs:752-809` persists `PermissionAsked` and waits 600 s even when no live UI can answer; PRD section 5 wants an immediate failure.
   **Fix:** add a liveness check (`UiBridgeTransport::is_live()` or SSE subscriber count) and reject immediately with kind `permission_unavailable`.
8. **The `fnscope mcp` stdio front-end is not one-tool in Code Mode.** `mcp.rs:900-1117` merges its legacy tool list with the native list, and `mcp.rs:126-166` executes legacy tools locally/over HTTP outside the code gate; PRD scenario 10 / A-CM12 fail for this host.
   **Fix:** when the native list is exactly `[code.run]`, return only it and reject legacy names.

### P2 - parity, diagnostics, tests, trade-offs

9. **`describe` is lossy, not exact.** `code_mode.rs:991-1043` drops `anyOf`/`oneOf` and nested required fields/types; GRILL A-CM3 and PRD section 3 promise the exact schema. **Fix:** return the full schema under a budget, or add `fnscope.describe(name, {full:true})` that includes `anyOf` and nested required.
10. **No manifest is injected.** `code_mode.rs:512-537` and `guidance.rs:131-148` describe the SDK but never the tool names; the model must probe `list`/`describe` (PRD `CodeManifest`, A-CM3). **Fix:** generate a name (+ one-line description) manifest from the registry and put it in the cached prompt section.
11. **The output cap is not typed.** `code_mode.rs:1273-1290` silently stops at 4 MiB via `take`, then the loop sees `Closed` (`code_mode.rs:277`) and reports a generic failure (`code_mode.rs:458-473`), not `code_limit` (A-CM10). **Fix:** have the reader report a cap hit and set `stop_reason = code_limit`.
12. **The permission-flag retry can double-run a script.** `code_mode.rs:1348-1355` retries when stderr contains `bad option`/`unknown option`, stdout is empty and no nested call happened; a script that failed early with such text but performed a network side effect would run twice. **Fix:** track `saw_output`/exit timing and retry only on a Node startup parse error before any script byte ran.
13. **TypeScript on Node 23.0-23.5 may still need the flag.** `code_mode.rs:324-335` passes `--experimental-strip-types` only for Node 22; Node 23 enabled it by default only in 23.6. **Fix:** gate on `< 23.6` or retry when the flag error is reported.
14. **WSL/Windows path handling is incomplete.** `code_mode.rs:1488-1496` canonicalizes a bare `node`, which fails for a PATH-resolved `node.exe`, so translation is skipped; `apply_clean_env` (`runner/mod.rs:319-339`) gives a Windows child Linux `TEMP`/`HOME`; and `--allow-fs-write` is never passed although A-CM6 requires scratch write (`code_mode.rs:159-163`). **Fix:** resolve node to an absolute path via PATH before the extension check, convert/omit temp env on the Windows lane, and add the write flag or stop pointing `TEMP` at a read-only scratch.
15. **No cancel link and no interrupt during a long nested call.** `mcp_bridge.rs:243` creates a fresh `CancelToken`; `code_mode.rs:232`/`247` checks only between lines, so a slow tool blocks timeout/cancel.
    **Fix:** wire the run's token and check it around dispatch.
16. **Plan mode denies some reads it advertises.** `permission.rs:68-99` lacks `annotation.list/get`, `skill.list/get`, `blueprint.listDrafts/getDraft/getSchema`, so the "reads still succeed" promise fails. **Fix:** derive the plan allow-list from the catalog's plan set.
17. **`rescanned` is reported on failure.** `code_mode.rs:409-416` ignores the `rescan` error and sets `true`. **Fix:** set it only on `Ok`.
18. **The call log drops the newest calls.** `code_mode.rs:1145-1149` keeps the first 40 entries; the failing tail is what the next step needs. **Fix:** keep the tail (and every failed entry).
19. **Trace fields are incomplete.** `code_mode.rs:837-849` lacks the call id and `code_mode.rs:475-488` lacks `spillPath` (A-CM11). **Fix:** add both.
20. **Tests can pass while the bridge is broken.** `code_mode.rs:1794-1829` and `1831-1862` treat any `!result.ok` as an environment skip; there are no tests for Ask/Once/Reject, timeout, cancel, max calls, spill, rescan count or the WSL lane. **Fix:** assert a known environment reason before skipping; add a fake-host test for each cap and reply.
21. **Gate evidence overclaims.** `VERIFY-native-code-mode.md:19-24` says PASS, while `.reports/native-code-mode/verification.md:10-17` says PENDING and no command logs are attached. **Fix:** mark pending or attach the real output.

## Verified correct

By code reading; no cargo, build, server or repo test was run in this review (one read-only Node permission probe was run outside the repo).

- One advertised tool in the built-in loop: `discovery.rs:45-48`, `model.rs:520-523`, `run/tests.rs:1069-1136`.
- The HTTP MCP endpoint lists one tool in code mode and rejects other names: `mcp_bridge.rs:97-109`, `mcp_bridge.rs:194-260`.
- No permission double-check after an Ask: `ApprovedGate` is keyed by call id (`code_mode.rs:905-928`); Ask/Replied use unique `code-<run>-<seq>` ids and a store failure fails closed (`code_mode.rs:742-809`, `1064-1114`).
- Plan-mode nested mutation is denied before dispatch (`code_mode.rs:742-750`); the covering test is skippable.
- `code.run` cannot recurse: `run/mod.rs:559-570` plus `code_mode.rs:122-137`.
- Legacy modes are untouched: the legacy prompt is byte-identical (`model.rs` diff), the MCP override is ignored outside code (`mcp_bridge.rs:152-187`), engine ids/env are preserved (`opencode.rs:1115`, `1270-1296`, `1428-1436`), and the default stays `mcp` (`ai_settings.rs:49`, `343-350`).
- Clean env drops provider keys, tokens, DB and project paths (`runner/mod.rs:319-339`); scratch is 0700 and removed.
- The protocol is newline-safe (`JSON.stringify` in the SDK, `serde_json` in `code_mode.rs:931-942`); responses are bounded by tails and pipe caps.
- CLI `code`: script/json conflict, js/ts normalization, and result+call-log rendering (`code.rs:62-124`).

## A/B reading

Retained: Code 13 steps / 68 nested calls / 143,789 total (31,398 reasoning) / 515 s vs MCP 18 steps / 685,697 total (10,190 reasoning) / 310.6 s.
- **Solid:** -79% total, -75% input, -85% cached; final seal and a live hotel test. One run per arm, so this is an anecdote, not a confidence interval.
- **Steps missed (13 vs 3-6):** 12 `code.run` scripts (~5.7 nested calls each), 2 `ActionFailed` = 2 aborted scripts; no manifest in the prompt; lossy `describe`; the codegen stub fallback forced a hand-written controller; ids from an earlier script are lost unless explicitly returned.
- **Reasoning missed (31.4k vs 10.2k, +208%):** ~2.6k per step vs ~0.57k; code synthesis plus schema guessing plus debugging aborted scripts; duplicated code guidance in `guidance.rs`, `model.rs`, `compose_prompt` and the tool description; and more nested work (68 vs 47).
- **Wall time (+66%):** generation-bound - reasoning+output is ~41k tokens at ~80 tok/s vs ~21k at ~67 tok/s. Input-token savings do not buy latency. The "1 rescan" counts only `RescanCoordinator` calls; per-write rescans are invisible in that number.
- **High-leverage fixes:** inject the manifest; return exact `describe` schemas; make SDK errors non-fatal (or instruct try/catch per call); include ids in the call log; fix codegen parity; batch rescans; consolidate the duplicated guidance; then repeat the A/B before claiming a step win.
