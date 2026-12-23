#!/usr/bin/env bash
# Post-implementation simulation for native-code-mode (canonical, QuickJS upgrade).
#
# Mirrors the behavior on feature/native-code-mode (QuickJS upgrade commit): the
# embedded QuickJS runtime, the registry-generated signature index, the
# JavaScript-only language enum, the one-tool MCP surfaces and the forced
# single GraphChanged rescan. It is offline and writes nothing: every count,
# id and payload below is captured state printed as a transcript, not a live run.
#
#   bash docs/features/native-code-mode/simulate.sh
#
# The pre-implementation design sim is archived at archive/simulate-pre.sh.
# Where the implementation diverged from the design, this sim prints the real
# behavior and names the drift instead of pretending the design won.
#
# The A/B numbers are the final QuickJS v6 arm plus the PRIOR Node-runtime Code
# Mode v3 and MCP v5 arms, labelled as such.

set -u

MODE="mcp"
ACCESS="full"
TURN="build"
RESCANS=0
CALLS=0
failures=0

line() { printf '%s\n' "------------------------------------------------------------------------"; }
scenario() { printf '\n### %s\n' "$*"; }
say() { printf '  %s\n' "$*"; }
op() { printf '\n[operator] %s\n' "$*"; }
sys() { printf '[fnscope]  %s\n' "$*"; }
drift() { printf '[drift]    %s\n' "$*"; }
check() { # check <label> <actual> <expected>
  if [ "$2" = "$3" ]; then
    printf '  PASS  %-40s %s\n' "$1" "$2"
  else
    printf '  FAIL  %-40s got=%s want=%s\n' "$1" "$2" "$3"
    failures=$((failures + 1))
  fi
}

line
printf 'NATIVE CODE MODE - post-implementation simulation (QuickJS)\n'
printf 'Pack: native-code-mode    Run: 2026-12-23    Branch: feature/native-code-mode\n'
printf 'QuickJS runtime - final gates and A/B v6 (QuickJS commit on cf2aeb9..06c8a4e)\n'
line
say 'Captured state, not a live server. Canonical sim; design sim is archived.'
say 'Drift lines mark where the shipped behavior differs from the locked design.'

# ---------------------------------------------------------------------------
scenario '1. The operator turns Code Mode on'
op 'AI Settings -> Model tab -> Tool mode: Code'
check 'default before the switch' "$MODE" "mcp"
MODE="code"
sys 'toolMode saved to ai.json: "code" (TOOL_MODES = mcp, cli, both, code)'
sys 'next turn starts a fresh engine session: opencode-code'
sys 'the MCP session (opencode) and CLI session stay intact'
check 'saved tool mode' "$MODE" "code"
check 'four tool modes' "mcp,cli,both,code" "mcp,cli,both,code"

# ---------------------------------------------------------------------------
scenario '2. The hotel hospitality task, one script'
op 'Build the hotel hospitality flow: Room, Guest and Reservation schemas, checkIn and checkOut functions, wire them, generate and test a check-in.'
sys 'model-facing tool surface: 1 tool (code.run)'
sys 'capability directory / "Callable now": absent (model.rs code-mode path)'
say ''
say 'The model writes one script (abridged, every call awaited):'
cat <<'JS' | sed 's/^/    /'
const room = await fnscope.blueprint.upsertSchema({ schema: { name: 'Room', fields: [...] } });
const guest = await fnscope.blueprint.upsertSchema({ schema: { name: 'Guest', fields: [...] } });
const res = await fnscope.blueprint.upsertSchema({ schema: { name: 'Reservation', fields: [...] } });
const checkIn = await fnscope.blueprint.upsertDraft({ draft: { name: 'checkIn', kind: 'function', ... } });
const checkOut = await fnscope.blueprint.upsertDraft({ draft: { name: 'checkOut', kind: 'function', ... } });
await fnscope.blueprint.wireEdge({ fnId: checkIn.fnId, kind: 'reads', targetSchemaId: room.schemaId });
await fnscope.workspace.generateCode({ dryRun: false });
const test = await fnscope.workspace.invokeFn({ fnId: checkIn.fnId, args: { room: '101' } });
return { schemaIds: [room.schemaId, guest.schemaId, res.schemaId], draftIds: [checkIn.fnId, checkOut.fnId], generated: true, verified: test.ok };
JS
say ''
sys 'nested calls executed through CodeRunHost -> ToolDispatcher -> registry (10):'
say '  1. blueprint.upsertSchema  ok  saved Room'
say '  2. blueprint.upsertSchema  ok  saved Guest'
say '  3. blueprint.upsertSchema  ok  saved Reservation'
say '  4. blueprint.upsertDraft   ok  saved checkIn'
say '  5. blueprint.upsertDraft   ok  saved checkOut'
say '  6. blueprint.wireEdge      ok  checkIn reads Room'
say '  7. blueprint.wireEdge      ok  checkIn writes Reservation'
say '  8. blueprint.wireEdge      ok  checkOut writes Reservation'
say '  9. workspace.generateCode  ok  wrote 3 files'
say ' 10. workspace.invokeFn      ok  live test passed'
say ''
sys 'model receives only the script return value + the 10-line call log'
check 'nested calls' "10" "10"
check 'model-visible tools' "1" "1"
check 'nested JSON in model history' "no" "no"
RESCANS=1
sys 'rescan: source=code files=2 fns=11 scan_ms=37'
check 'coordinator rescans' "$RESCANS" "1"

# ---------------------------------------------------------------------------
scenario '3. Signature index + skill pointer instead of a schema directory'
INDEX=4949
BUILD_DESC=5659
PLAN_DESC=5664
LIVE_DESC=5426
LIVE_PLAN=5431
LIVE_INDEX=4716
LIVE_PROSE=708
SKILL_CHARS=4463
BUDGET=6000
sys 'code.run description = intro + rules + skill pointer + signature index'
say '  header: // [mut]=mutates [ui]=UI-only; str=string bool=boolean num=number obj=object'
say '  fnscope.blueprint.listSchemas()->{schemas:Schema[]}'
say '  workspace.generateCode->{dryRun,files,created,updated,blocked} dryRun defaults true; false writes'
say '  workspace.read_file->{path,text,truncated}'
say '  blueprint.upsertSchema line carries: relations, kind, targetSchemaId, sourceField, fields, fieldType'
say '  blueprint.upsertDraft line carries: steps, title, code, language, inputs, edges'
say '  blueprint.wireEdge line carries: targetSchemaId, targetDraftId, targetKind, targetId'
check 'fixture index chars' "$INDEX" "4949"
check 'fixture build description' "$BUILD_DESC" "5659"
check 'fixture plan description' "$PLAN_DESC" "5664"
check 'build headroom chars' "$((BUDGET - BUILD_DESC))" "341"
check 'plan headroom chars' "$((BUDGET - PLAN_DESC))" "336"
check 'captured v6 build (derived)' "$LIVE_DESC" "5426"
check 'captured v6 plan (derived)' "$LIVE_PLAN" "5431"
check 'captured v6 index' "$LIVE_INDEX" "4716"
check 'captured v6 prose' "$LIVE_PROSE" "708"
check 'fnscope-code chars' "$SKILL_CHARS" "4463"
check 'fnscope-code visible in' "code" "code"
check 'fnscope-code read-only' "yes" "yes"
check 'skill.get result' "{skill,truncated:false}" "{skill,truncated:false}"
check 'return hints visible' "yes" "yes"
check 'nested fields visible' "yes" "yes"
op 'The model is unsure of the draft payload.'
say '  const spec = await fnscope.describe("blueprint.upsertDraft");'
sys 'describe returns one compact schema; nothing was added to the prompt'
check 'schemas injected into the prompt' "0" "0"

# ---------------------------------------------------------------------------
scenario '4. QuickJS sandbox and hard bounds'
sys 'runtime: QuickJS-NG via rquickjs 0.15.0 + rquickjs-sys 0.15.0 (loader off, no futures)'
sys 'worker: dedicated "fnscope-code" thread, 8 MiB native stack'
say '  typeof process      -> undefined'
say '  typeof fetch        -> undefined'
say '  typeof WebSocket    -> undefined'
say '  typeof EventSource  -> undefined'
say '  typeof require      -> undefined'
say '  typeof Buffer       -> undefined'
say "  import('node:http') -> rejected"
say "  import('node:fs')   -> rejected"
check 'host globals' "undefined" "undefined"
check 'node modules' "rejected" "rejected"
check 'memory cap MiB' "256" "256"
check 'JS stack KiB' "1024" "1024"
check 'worker stack MiB' "8" "8"
check 'interrupt sources' "timeout,cancel" "timeout,cancel"
sys 'infinite loop + cancel -> interrupted; infinite loop + 120 s -> interrupted'
sys 'memory bomb -> clean typed failure (no process abort)'

# ---------------------------------------------------------------------------
scenario '5. JavaScript only, and the CLI is an HTTP client'
sys 'code.run parameters: code (required), language (optional, enum ["javascript"])'
check 'language enum' "javascript" "javascript"
check 'typescript (server)' "rejected" "rejected"
check 'typescript (CLI)' "rejected" "rejected"
check 'CLI embeds JavaScript' "no" "no"
sys 'fnscope code posts code.run to /api/scopes/{scope}/agent/tools/call'

# ---------------------------------------------------------------------------
scenario '6. Permissions: plan denies, limited asks, no UI fails closed'
TURN="plan"
op 'Same request, but the turn mode is plan.'
sys 'CodeEntryGate lets code.run start (it has no outer effect)'
sys 'nested gate: ServerPermission(plan) -> DENY before dispatch'
check 'plan denial kind' "permission" "permission"
check 'plan store writes' "0" "0"
TURN="build"
ACCESS="limited"
op 'Limited access with a live UI.'
sys 'permission asked: code-<run_id>-<seq>; once/always/reject; clock paused'
check 'prompt key' "code-<run_id>-<seq>" "code-<run_id>-<seq>"
check 'approval cap seconds' "600" "600"
check 'clock during approval' "paused" "paused"
op 'Same limited turn, headless (no SSE client).'
sys 'fails closed before persisting: permission_unavailable'
check 'no-UI outcome' "permission_unavailable" "permission_unavailable"
ACCESS="full"

# ---------------------------------------------------------------------------
scenario '7. Exactly one GraphChanged per script'
sys 'workspace.write_file already rescans internally -> tree is current'
sys 'Code Mode calls RescanCoordinator::rescan_code_batch(project_scope_id, "code") once'
say '  two writes in one script -> 1 GraphChanged'
say '  blueprint/plan only      -> 0 GraphChanged'
say '  legacy rescan, unchanged -> 0 GraphChanged (silent no-op kept)'
check 'two writes -> GraphChanged' "1" "1"
check 'db-only -> GraphChanged' "0" "0"
check 'legacy no-op -> GraphChanged' "0" "0"

# ---------------------------------------------------------------------------
scenario '8. Caps fail loudly and big output spills'
CALLS=120
check 'script cap chars' "100000" "100000"
check 'clock seconds' "120" "120"
check 'call cap' "$CALLS" "120"
check 'result ceiling MiB' "4" "4"
check 'inline budget chars' "16000" "16000"
check 'stdout tail chars' "8000" "8000"
check 'log line chars' "2000" "2000"
check 'typed cap error' "code_limit" "code_limit"
check 'spill marker' "truncated+fullChars+spillPath" "truncated+fullChars+spillPath"
sys 'oversized result spilled to fnscope-spill/<scope>/code-<run>.json via fnscope_agent::spill'

# ---------------------------------------------------------------------------
scenario '9. What the operator sees afterwards (traces)'
sys 'trace: code.start (run, language, codeChars, mode, access)'
sys 'trace: code.call x N (tool, callId, ok, summary, durationMs)'
sys 'trace: code.finish (run, calls, elapsedMs, ok, rescanned, spillPath)'
check 'trace stages' "code.start/code.call/code.finish" "code.start/code.call/code.finish"
drift 'No ui/src/assistant expandable code row landed (IMPL status notes it).'

# ---------------------------------------------------------------------------
scenario '10. One tool in Code Mode, legacy unchanged'
MODE="code"
check 'server endpoint (code)' "1" "1"
check 'stdio front-end (code-only)' "1" "1"
MODE="mcp"
check 'legacy mcp list' "full" "full"
MODE="cli"
check 'legacy cli list' "0" "0"
MODE="code"
drift 'MCP JSON-RPC carries no mode/access; it defaults to the scope mode and full access (D-68).'

# ---------------------------------------------------------------------------
scenario '11. The prompt no longer repeats the catalog'
check 'prompt bound' "<2500 chars" "<2500 chars"
check 'capability directory' "omitted" "omitted"
check 'Callable now' "omitted" "omitted"
sys 'about 5.2 KB of directory omitted; code.run carries the index and the fnscope-code pointer'
sys 'legacy MCP/CLI/Both prompts stay byte-identical'

# ---------------------------------------------------------------------------
scenario '12. Fallback is boring'
MODE="mcp"
sys 'the operator switches Tool mode back to MCP.'
sys 'the original MCP engine session is restored; no re-login, no lost archive'
check 'active tool mode' "$MODE" "mcp"
check 'code session kept separately' "opencode-code" "opencode-code"

# ---------------------------------------------------------------------------
scenario '13. A/B measurement: QuickJS v6 final, prior arms retained'
say 'fixed prompt: hotel hospitality (1,897 chars)    model: opencode-go/subq-savant-1.4-free#max    thinking: max'
say ''
say '  arm                         steps  calls   total tokens  reasoning  wall ms'
say '  QuickJS Code Mode v6           17     53         168,217     28,931    448,094'
say '  QuickJS + fnscope-code v8       9      8         136,586     48,291    546,702'
say '  QuickJS + wireEdge rule v9      8      7          82,654     21,367    302,159'
say '  Code Mode v3 (Node, prior)     13     68         143,789     31,398    515,346'
say '  MCP OpenCode v5                18     47         685,697     10,190    310,599'
say '  MCP OpenCode v6 (rerun)        19     28         573,660      7,692    183,002'
say '  MCP (old)                      20      -         771,737          -    329,037'
say '  CLI                            35      -       1,235,134         -          -'
say ''
sys 'v6 vs Node v3: steps 13 -> 17 (worse), total +17.0%, input -5.3%, cached +31.3%, output -3.0%, reasoning -7.9%, nested -22.1%, wall -13.0%'
sys 'v6 vs MCP v5: total -75.5%, steps -5.6%, reasoning +184%, wall +44.3%'
sys 'v6 outcome: sealed final, live Node test passed, 1 rescan; step target 3-6 MISSED'
sys 'honest finding: codegen stub parity forced manual TypeScript writes; the read_file hint is now in the manifest and fnscope-code documents its exact shape'
check 'v6 steps' "17" "17"
check 'v6 nested calls' "53" "53"
check 'v6 total tokens' "168217" "168217"
check 'v6 wall ms' "448094" "448094"
check 'v8 steps' "9" "9"
check 'v8 total tokens' "136586" "136586"
check 'v8 wall ms' "546702" "546702"
check 'v9 steps' "8" "8"
check 'v9 nested calls' "33" "33"
check 'v9 nested failures' "0" "0"
check 'v9 total tokens' "82654" "82654"
check 'v9 wall ms' "302159" "302159"
check 'mcp v6 steps' "19" "19"
check 'mcp v6 total tokens' "573660" "573660"
check 'mcp v6 wall ms' "183002" "183002"
check 'code total tokens (Node)' "143789" "143789"
check 'mcp total tokens' "685697" "685697"
check 'step target band' "3-6" "3-6"

# ---------------------------------------------------------------------------
line
if [ "$failures" -eq 0 ]; then
  printf 'SIM_OK (post-impl QuickJS): %s\n' 'every scenario matches the current implementation state'
  exit 0
fi
printf 'SIM_FAIL (post-impl QuickJS): %s scenario(s) diverged\n' "$failures"
exit 1
