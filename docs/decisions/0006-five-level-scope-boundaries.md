# 0006 - Scope boundaries keep internal detail and collapse external call edges

Status: accepted 2026-12-13.

## Context

The workspace could focus one function, but a whole file, crate or project was
either a flat list or an unbounded graph. An agent or user needs to stay inside a
narrow boundary without losing awareness of who calls into it or what it calls
out to.

## Decisions

- **Five explicit levels.** `function`, `class`, `file`, `module` and `project`
  are resolved by `fnscope_core::resolve_boundary` from a name, symbol id or
  path. The same resolver backs `workspace.setFocus`, `app.focus`, the scope bar
  and `ScreenSnapshot`.
- **Internal detail, external pins.** A boundary keeps every internal function
  and internal edge. Every edge crossing the boundary becomes an inbound or
  outbound `BoundaryEdge`, grouped by external module for the canvas pins and the
  prompt.
- **The prompt mirrors the canvas.** `boundary_prompt` lists internal symbols in
  full and cross-boundary edges as compact module-grouped lines. The snapshot
  reports internal node and pin counts so the model can describe what is visible.
- **Zoom is deterministic.** Outward: function/class -> file -> module ->
  project. Inward: project -> module -> file -> function, preferring the selected
  function when it belongs to the current boundary.
- **Pins are interactive.** Opening a pin lists the real `caller -> target @
  file:line` rows; source peek reads the external file and Focus jumps to that
  function as a new function-level boundary.

## Why

A boundary is the right unit for architectural explanation: it has a stable
inside and a countable outside. Pins preserve the outside without letting it
swamp the canvas or prompt.

## Consequences

- Wide boundaries cap the canvas at the existing node limit and say so; the
  count in the snapshot still reports the full internal set.
- External groups are deduplicated by module, file, line and endpoint names.
- The UI mirror resolves from the already-loaded graph; the server re-resolves
  untrusted snapshot targets against its own scanned graph before using them.
