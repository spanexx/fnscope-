# 0007 - Pre-seal caller checks and stateful live runs

Status: accepted 2026-12-13.

## Context

A narrow edit can compile in its own file and break a caller in another file or
crate. The agent also could run one TypeScript method but not a stateful class
sequence, and WSL often has an older Node than the Windows install.

## Decisions

- **The impact check is a seal gate, not a warning.** After a mutation the server
  runs the stack checker and records the external caller/test files from
  `symbol_breadcrumbs` in the `Diagnostics` event. A failed report keeps `#sN`
  open, feeds the real compiler/test lines back, and allows two repair turns
  before sealing `stuck`.
- **Probe for a capable Node.** The runner checks `FNSCOPE_NODE`, `node`,
  `nodejs` and the Windows Node path under WSL, choosing the first Node 22+
  binary. It never silently drops to Node 20 type-stripping.
- **TypeScript is typechecked, not guessed.** When `tsconfig.json` and a local
  `tsc` exist, `workspace.invokeFn` runs `tsc --noEmit` first and returns its
  diagnostics instead of executing a broken module.
- **One receiver, many methods.** `InvokeRequest.calls` carries an ordered method
  sequence. The Node harness constructs the class once and returns each step's
  result plus a JSON-safe `finalState`.
- **Other runtimes say no.** Multi-step sequences are a TypeScript/JavaScript
  capability in this stage; Python, Go and Rust return an explicit reason rather
  than pretending to support them.

## Why

The caller is the user-visible contract. Catching a kickback before sealing is
cheaper and safer than a clean-looking scope that broke another file. Probing
Node versions makes the same command work from WSL, Windows and CI.

## Consequences

- A failed check can spend two extra model steps; the cap is intentional.
- The checked list is evidence, not authorization; the command still runs in the
  project root under the existing bounded runner.
- Cross-root caller files are recorded, but the current checker runs in the
  mutated project root; a cross-root check is a later extension.
