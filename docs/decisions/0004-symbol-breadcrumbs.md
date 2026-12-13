# 0004 - Index cross-scope symbol breadcrumbs instead of trusting a single scan

Status: accepted 2026-12-13.

## Context

The scanner resolves calls inside one root. An exported function called from a
sibling crate, a test or a route registry therefore shows `0 callers` and the
assistant cannot tell dead code from an untrusted entry point. Reading the
caller is also impossible when it lives outside the focused root.

## Decisions

- **Schema 13 adds `symbol_breadcrumbs`.** One row is one pointer: a definition,
  an export hop, an external call site, an indirect registration or a test
  reference. Indexes cover `symbol_name`, `def_file` and `caller_file`.
- **Linking is a separate workspace pass.** `fnscope-core::link_breadcrumbs`
  reads every registered root and derives exports (`pub`, `export`, `__all__`),
  re-export chains, call sites, registry/test references and boundary flags from
  source text and the scanned graphs. The server rebuilds the index after a scan,
  refresh or generation.
- **Names are tokenized, capped and de-duplicated.** A name defined more than
  four times (`new`, `get`, `run`) is ambiguous and is not indexed as a caller
  target. Per-symbol call/indirect caps keep the payload compact and the pass
  linear.
- **`workspace.read_file` may read any registered root.** The active root is
  tried first; the store's project list supplies the remaining roots. Paths are
  still canonicalized and contained.
- **`workspace.traceSymbol` is a core read tool.** It returns definitions,
  exports, external callers, indirect/test references and boundary flags, and is
  allowed in plan and both access levels.
- **The UI badge is split, not flat.** `0 local · N external (exported)` or
  `0 direct · N indirect refs` opens a popover of `file:line` traces; clicking a
  row opens a source peek at that line, reading from the caller's own root.

## Why

A single-root call graph cannot answer "is this reachable from untrusted input?"
without guessing. A compact, workspace-wide pointer index is cheap to rebuild,
understandable to the model, and keeps the scanner unchanged. The heuristic
favours recall with hard caps, and the tool plus source peek let the agent verify
each pointer before judging exploitability.

## Consequences

- The index is a heuristic: common names and generated files may be skipped or
  ambiguous; `traceSymbol` reports counts instead of claiming completeness.
- The linking pass scans source text, so its cost grows with workspace size. It
  runs after scans, not on every request.
- Store schema is 13; the migration is additive and in place.
