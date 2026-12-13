# 0005 - Let tools drive the screen through acked UI commands

Status: accepted 2026-12-13.

## Context

The agent could read the workspace but not see what the user was looking at or
move the screen. A natural next step is embodied control: the model can switch
views, focus a target, highlight a risk and open a panel, then reason from the
resulting screen. The browser is the only component that can perform those
actions, and it may be on another machine.

## Decisions

- **The snapshot travels with the ask.** The UI builds a compact `screenSnapshot`
  (view, focus, selection, panels, invoke mode, visible error, active highlight)
  and the server appends it to the dynamic context every step. It is prompt-only
  and never archived.
- **The server emits commands; the browser acknowledges them.** `UiCommand`
  reuses the durable event stream. A tool waits on a process-wide pending map for
  `ui-ack` and returns the ack's snapshot as its observation. Six seconds is the
  timeout; a timeout is a failed observation, not a hung turn.
- **Commands are first-class core tools.** They are advertised in Plan and Build
  and allowed by the plan policy and both access levels, because navigation is
  not a mutation.
- **`app.setInvokeMode` is a real run override.** The UI stores the choice and
  sends `InvokeRequest.live`; the server uses the configured live mode when one
  exists, otherwise picks a runner from the file extension. Simulation is an
  explicit `live:false`.
- **The UI applies the command before acking.** The ack carries the snapshot
  after React has applied the view/focus/panel/highlight state, so the model's
  observation reflects the actual screen.

## Why

The model needs eyes and a body to explain a flow visually. Putting the state in
the prompt keeps every step grounded, and using the existing event log avoids a
second control channel. The ack boundary makes "the screen moved" observable
instead of assumed.

## Consequences

- A disconnected browser yields `timedOut:true` after six seconds; the agent can
  continue with file evidence.
- Highlights are transient UI state and are reported in the snapshot, not stored
  as project data.
- `screenSnapshot` is untrusted input from the browser; it only steers wording
  and UI commands, never file or shell authorization.
