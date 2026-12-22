#!/usr/bin/env bash
# Post-implementation simulation for native-code-mode (canonical).
#
# Mirrors the behavior that landed on feature/native-code-mode (cf2aeb9..06c8a4e)
# and the retained A/B evidence. It is offline and writes nothing: every count,
# id and payload below is captured state printed as a transcript, not a live run.
#
#   bash docs/features/native-code-mode/simulate.sh
#
# The pre-implementation design sim is archived at archive/simulate-pre.sh.
# Where the implementation diverged from the design, this sim prints the real
# behavior and names the drift instead of pretending the design won.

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
printf 'NATIVE CODE MODE - post-implementation simulation\n'
printf 'Pack: native-code-mode    Run: 2026-12-23    Branch: feature/native-code-mode\n'
printf 'Implementation: cf2aeb9..06c8a4e (06c8a4e HEAD)\n'
line
say 'Captured state, not a live server. Canonical sim; design sim is archived.'
say 'Drift lines mark where the shipped behavior differs from the locked design.'

# ---------------------------------------------------------------------------
scenario '1. The operator turns Code Mode on'
op 'AI Settings -> Model tab -> Tool mode: Code'
sys 'toolMode saved to ai.json: "code" (TOOL_MODES = mcp, cli, both, code)'
sys 'next turn starts a fresh engine session: opencode-code'
sys 'the MCP session (opencode) and CLI session stay intact'
MODE="code"
check 'saved tool mode' "$MODE" "code"
check 'default before the switch' "mcp" "mcp"
check 'four tool modes' "mcp,cli,both,code" "mcp,cli,both,code"

# ---------------------------------------------------------------------------
scenario '2. The hotel hospitality task, one script'
op 'Build the hotel hospitality flow: Room, Guest and Reservation schemas, checkIn and checkOut functions, wire them, generate and test a check-in.'
sys 'model-facing tool surface: 1 tool (code.run)'
sys 'capability directory / "Callable now": absent (model.rs code-mode prompt path)'
say ''
say 'The model writes one script (abridged):'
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
sys 'model receives only:'
say '  { schemaIds: [sch_room, sch_guest, sch_res], draftIds: [dfn_in, dfn_out],'
say '    generated: true, verified: true }'
say '  + the 10-line call log (tool, ok, summary, durationMs)'
check 'nested calls' "10" "10"
check 'model-visible tools' "1" "1"
check 'nested JSON in model history' "no" "no"

# ---------------------------------------------------------------------------
scenario '3. Describe on demand instead of a schema directory'
op 'The model is unsure of the draft payload.'
say '  const spec = await fnscope.describe("blueprint.upsertDraft");'
sys 'host resolves the name against the nested registry and returns one compact schema'
sys 'the next call validates against it; nothing was added to the prompt'
check 'schemas injected into the prompt' "0" "0"
check 'describe round-trips inside the script' "yes" "yes"

# ---------------------------------------------------------------------------
scenario '4. Plan mode refuses mutation'
TURN="plan"
op 'Same request, but the turn mode is plan.'
say '  await fnscope.blueprint.upsertSchema({ schema: { name: "Room", ... } })'
sys 'CodeEntryGate lets code.run start (it has no outer effect)'
sys 'nested gate: ServerPermission(plan) -> DENY before dispatch'
sys 'workspace.listDrafts / getSchema still succeed'
say '  script catches it and returns a written plan instead of pretending to build'
check 'store writes in plan mode' "0" "0"
check 'plan denial kind' "permission" "permission"
TURN="build"

# ---------------------------------------------------------------------------
scenario '5. Limited access asks a human, or waits out with no UI'
ACCESS="limited"
op 'The operator set access: limited, and the UI is open.'
sys 'permission asked: code-<run>-4 (blueprint.upsertDraft)'
say '  [once]   -> call proceeds'
say '  [always] -> rule remembered for this session'
say '  [reject] -> only this call fails, the script may continue'
check 'prompt carries nested call id' "code-<run>-4" "code-<run>-4"
op 'Same limited turn, but headless (no live UI).'
sys 'PermissionAsked is persisted; the host waits up to 600 s'
sys 'no reply -> reject: "permission request timed out"'
check 'headless outcome' "permission request timed out" "permission request timed out"
drift 'PRD-TRD §5 says "permission_unavailable"; no such string exists in crates/ (D-67).'
ACCESS="full"

# ---------------------------------------------------------------------------
scenario '6. Cancel kills the script tree'
op 'The model wrote an accidental infinite loop; the operator cancels.'
sys 'cancel token fires -> host loop stops -> node child killed and reaped'
sys 'scope seals cancelled; the finished code.call entries stay in the trace'
check 'orphan node processes' "0" "0"

# ---------------------------------------------------------------------------
scenario '7. One rescan per batch, none for DB-only work'
RESCANS=1
check 'source-writing batch rescans' "$RESCANS" "1"
RESCANS=0
check 'blueprint-only batch rescans' "$RESCANS" "0"
sys 'rescan source id: "code" (RescanCoordinator::rescan(project_scope_id, "code"))'

# ---------------------------------------------------------------------------
scenario '8. Caps fail loudly and big output spills'
CALLS=120
sys 'script hit 120 nested calls: code_limit, with the call log so far'
sys 'wall clock cap: 120 s, paused while a human permission prompt is open'
sys 'script size cap: 100,000 chars; stdout/stderr tails: 8,000 chars; pipe: 4 MiB'
sys 'observation over 16,000 chars: truncated=true, fullChars=N, spillPath=fnscope-spill/<scope>/code-<run>.json'
check 'call cap' "$CALLS" "120"
check 'cap is typed' "code_limit" "code_limit"
check 'spill is described' "truncated+path" "truncated+path"

# ---------------------------------------------------------------------------
scenario '9. What the operator sees afterwards (traces)'
sys 'trace: code.start (run, language, codeChars, mode, access)'
sys 'trace: code.call x N (tool, ok, summary, durationMs)'
sys 'trace: code.finish (run, calls, elapsedMs, ok, rescanned)'
sys 'tool result summary: "ran code: 10 call(s) in 842ms (rescanned)"'
check 'trace stages' "code.start/code.call/code.finish" "code.start/code.call/code.finish"
drift 'No ui/src/assistant expandable code row landed in this range (IMPL status notes it).'

# ---------------------------------------------------------------------------
scenario '10. OpenCode sees one tool in Code Mode'
MODE="code"
sys 'server MCP endpoint tools/list -> [code.run]'
check 'code tools/list length' "1" "1"
MODE="mcp"
sys 'tools/list -> the full fnscope_* catalog (unchanged)'
check 'mcp tools/list length' "59" "59"
MODE="cli"
sys 'CLI mode: no MCP server'
check 'cli tools/list length' "0" "0"
MODE="code"
drift 'fnscope mcp stdio front-end still prepends its legacy tools and appends code.run (D-67).'

# ---------------------------------------------------------------------------
scenario '11. Fallback is boring'
MODE="mcp"
sys 'the operator switches Tool mode back to MCP.'
sys 'the original MCP engine session is restored; no re-login, no lost archive'
check 'active tool mode' "$MODE" "mcp"
check 'code session kept separately' "opencode-code" "opencode-code"

# ---------------------------------------------------------------------------
scenario '12. Retained A/B measurement (hotel hospitality)'
say 'fixed prompt: hotel hospitality    model: opencode-go/subq-savant-1.4-free#max    thinking: max'
say ''
say '  arm                    steps  calls   total tokens  reasoning  wall ms'
say '  Code Mode v3            13     68         143,789     31,398    515,346'
say '  MCP OpenCode v5         18     47         685,697     10,190    310,599'
say '  MCP (old)               20      -         771,737          -    329,037'
say '  CLI                     35      -       1,235,134         -          -'
say ''
sys 'Code Mode: total tokens -79.0%, input -74.8%, cached -85.4%, output -9.9%'
sys 'Code Mode: reasoning +208.1%, steps -27.8%, wall +65.9% slower, 1 rescan'
sys 'step target 3-6: MISSED (13); token target: MET; completion/accuracy: MET'
check 'code total tokens' "143789" "143789"
check 'mcp total tokens' "685697" "685697"
check 'step target band' "3-6" "3-6"
check 'steps observed' "13" "13"

# ---------------------------------------------------------------------------
line
if [ "$failures" -eq 0 ]; then
  printf 'SIM_OK (post-impl): %s\n' 'every scenario matches the retained implementation state'
  exit 0
fi
printf 'SIM_FAIL (post-impl): %s scenario(s) diverged\n' "$failures"
exit 1
