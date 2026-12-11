# PRD-TRD — fnscope modular ReAct agentic harness (P0–P5)

## Outcome

`fnscope`'s assistant becomes a server-owned ReAct coding agent. A user ask opens an Execution
Scope; the server runs model → tool → observation → model inside that scope; every step is an
append-only event rendered live in `#s<N>`; permissions suspend and resume the same tool call;
the scope seals on a final reply, a stuck verdict, or an interrupt.

## Behavioural contract

1. **P0 — events and scopes.** Additive store schema 9 stores `agent_scopes` and `agent_events`.
   `GET /api/scopes/{id}/assistant/scopes/{scope_id}/events` returns events for one scope. When
   no rows exist, it projects the historical `actions_json` into the same event view. The UI keeps
   its `#s<N>`/`#m<N>` pairing and falls back to action chips for historical turns.
2. **P1 — loop.** `crates/fnscope-agent` exposes a bounded controller (`max_steps` default 10),
   a typed event stream, and a validated tool registry. The server executes `read_file` and
   `list_dir`, persists events, and streams them over SSE. The drawer shows live rows.
3. **P2 — native tools.** Every fnscope action has a JSON Schema in the provider `tools` list.
   Invalid arguments become an `ActionFailed` observation and a bounded repair prompt. The fenced
   JSON path remains as a validated fallback.
4. **P3 — permissions and modes.** `allow`/`ask`/`deny` rules are last-match-wins with
   `deny > ask > allow`; `ask` suspends a oneshot inside the tool task; `once`/`always`/`reject`
   resume or feed back. `plan` denies writes; `build` is the default.
5. **P4 — real mutation.** `DraftFnStep` accepts `code`/`language`; codegen emits it. `write_file`,
   `patch_file`, real `rescan`, live `invoke`, and post-mutation diagnostics are available. A
   simulated run is labelled, never disguised.
6. **P5 — delegation.** A `task` tool spawns child scope `s<parent>.<k>` with an isolated context
   and returns a summary observation. An `ExternalHarness` trait and an MCP adapter register
   external tools under the same permission policy.

## Event contract

`ScopeOpened`, `StepStarted`, `ThoughtSummary`, `ActionProposed`, `PermissionAsked`,
`PermissionReplied`, `ActionStarted`, `Observation`, `Diagnostics`, `ActionFailed`,
`ScopeSealed`, `FinalReply`. Persist first, broadcast second. Every event carries a monotonic
per-scope `seq`; every action event carries `call_id`.

## Invariants

- A user turn archives only typed text; hidden context stays in the prompt tail.
- A scope id is durable; `#s2` belongs to `#m2` and never renumbers.
- A sealed scope is immutable.
- No tool result is invented: simulated, failed, and unavailable are distinct observations.
- The 50K memory builder remains the prompt budget authority; the event log is not pasted into
  the prompt.
