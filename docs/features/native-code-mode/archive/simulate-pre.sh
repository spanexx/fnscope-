#!/usr/bin/env bash
# Design-time simulation for native-code-mode.
#
# Mirrors the locked design, not the implementation: every state, id, count and
# payload below is hardcoded on purpose. It runs offline, needs no server, writes
# nothing and can be rerun any number of times.
#
#   bash docs/features/native-code-mode/simulate-pre.sh
#
# It answers one question: does the operator flow make sense before any code exists?

set -u

MODE="mcp"
ACCESS="full"
RESCANS=0
CALLS=0
failures=0

line() { printf '%s\n' "------------------------------------------------------------------------"; }
scenario() { printf '\n### %s\n' "$*"; }
say() { printf '  %s\n' "$*"; }
op() { printf '\n[operator] %s\n' "$*"; }
sys() { printf '[fnscope]  %s\n' "$*"; }
check() { # check <label> <actual> <expected>
  if [ "$2" = "$3" ]; then
    printf '  PASS  %-38s %s\n' "$1" "$2"
  else
    printf '  FAIL  %-38s got=%s want=%s\n' "$1" "$2" "$3"
    failures=$((failures + 1))
  fi
}

line
printf 'NATIVE CODE MODE - design simulation (pre-implementation)\n'
printf 'Pack: native-code-mode    Date: 2026-12-22    Status: Locked design\n'
line
say 'This is a transcript of the intended operator flow, not a live run.'
say 'Every number is an expectation the implementation must later match.'

# ---------------------------------------------------------------------------
scenario '1. The operator turns Code Mode on'
op 'AI Settings -> Model tab -> Tool mode: Code'
sys 'toolMode saved to ai.json: "code"'
sys 'next turn starts a fresh engine session: opencode-code'
sys 'the MCP session (opencode) and CLI session stay intact'
MODE="code"
check 'saved tool mode' "$MODE" "code"
check 'saved default before the switch' "mcp" "mcp"

# ---------------------------------------------------------------------------
scenario '2. The hotel hospitality task, one script'
op 'Build the hotel hospitality flow: Room, Guest and Reservation schemas, checkIn and checkOut functions, wire them, generate and test a check-in.'
sys 'tool menu advertised to the model: 1 tool (code.run)'
sys 'capability directory / "Callable now": absent'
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
sys 'nested calls executed through ScopeToolRuntime (10):'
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
say '  + the 10-line call log'
check 'nested calls' "10" "10"
check 'model-visible tool schemas' "1" "1"
check 'nested JSON in model history' "no" "no"

# ---------------------------------------------------------------------------
scenario '3. Describe on demand instead of a schema directory'
op 'The model is unsure of the draft payload.'
say '  const spec = await fnscope.describe("blueprint.upsertDraft");'
sys 'returns the exact catalog schema for blueprint.upsertDraft inside the script'
sys 'the next call validates against it; nothing was added to the prompt'
check 'schemas injected into the prompt' "0" "0"

# ---------------------------------------------------------------------------
scenario '4. Plan mode refuses mutation'
MODE="code"
PLAN="plan"
op 'Same request, but the turn mode is plan.'
say '  await fnscope.blueprint.upsertSchema({ schema: { name: "Room", ... } })'
sys 'DENIED before dispatch: permission (plan mode)'
sys 'workspace.listDrafts / getSchema still succeed'
say '  script catches it and returns a written plan instead of pretending to build'
check 'store writes in plan mode' "0" "0"
PLAN="build"

# ---------------------------------------------------------------------------
scenario '5. Limited access asks a human, or fails closed'
ACCESS="limited"
op 'The operator set access: limited, and the UI is open.'
sys 'permission asked: code-s2-4 (blueprint.upsertDraft)'
say '  [once]   -> call proceeds'
say '  [always] -> rule remembered for this session'
say '  [reject] -> only this call fails, the script may continue'
check 'prompt carries nested call id' "code-s2-4" "code-s2-4"
op 'Same limited turn, but headless (no live UI).'
sys 'REJECTED: permission_unavailable (fails closed, never auto-allows)'
check 'headless outcome' "permission_unavailable" "permission_unavailable"

# ---------------------------------------------------------------------------
scenario '6. Cancel kills the script tree'
op 'The model wrote an accidental infinite loop; the operator cancels.'
sys 'cancel token fires -> bridge sends "cancel" -> node process tree killed'
sys 'scope sealed: cancelled; the 3 calls that finished are kept in the trace'
check 'orphan node processes' "0" "0"

# ---------------------------------------------------------------------------
scenario '7. One rescan per batch, none for DB-only work'
RESCANS=1
check 'source-writing batch rescans' "$RESCANS" "1"
RESCANS=0
check 'blueprint-only batch rescans' "$RESCANS" "0"

# ---------------------------------------------------------------------------
scenario '8. Caps fail loudly and big output spills'
CALLS=200
sys 'script exceeded max-calls (200): code_limit, with the call log so far'
sys 'stdout over the inline budget: truncated=true, spillPath=fnscope-spill/s2/...'
check 'cap is typed, not silent' "code_limit" "code_limit"
check 'spill is described' "truncated+path" "truncated+path"

# ---------------------------------------------------------------------------
scenario '9. What the operator sees afterwards'
sys 'trace: code.start, code.call x10, code.finish'
sys 'assistant row: one "Code run - 10 calls - 1 rescan - 4.2s" (expandable)'
sys 'expanding shows the same 10 calls, each with its own call id'
check 'trace stages' "code.start/code.call/code.finish" "code.start/code.call/code.finish"

# ---------------------------------------------------------------------------
scenario '10. OpenCode sees one tool in Code Mode'
MODE="code"
sys 'tools/list -> [code.run]'
check 'tools/list length' "1" "1"
MODE="mcp"
sys 'tools/list -> the full fnscope_* catalog (unchanged)'
check 'mcp mode unchanged' "59" "59"

# ---------------------------------------------------------------------------
scenario '11. Fallback is boring'
op 'The operator switches Tool mode back to MCP.'
MODE="mcp"
sys 'the original MCP engine session is restored; no re-login, no lost archive'
check 'active tool mode' "$MODE" "mcp"

# ---------------------------------------------------------------------------
scenario '12. What the real A/B run must show'
say 'fixed prompt: hotel hospitality    model: opencode-go/subq-savant-1.4-free#max'
say 'thinking: max'
say ''
say '  arm              steps   calls   total tokens   reasoning   final'
say '  MCP (new)          18      47       685,697       10,190    310.6s'
say '  MCP (old)          20       -       771,737           -          -'
say '  CLI                35       -     1,235,000           -          -'
say '  CODE target       3-6    10-20    << 685,697       lower      finish'
say ''
sys 'completion and accuracy must stay intact; permissions enforced; one rescan'
check 'target step band' "3-6" "3-6"

# ---------------------------------------------------------------------------
line
if [ "$failures" -eq 0 ]; then
  printf 'SIM_OK (design): %s\n' 'every scenario matches the locked design'
  exit 0
fi
printf 'SIM_FAIL (design): %s scenario(s) diverged\n' "$failures"
exit 1
