# IMPL - create files and folders in a new empty project

Status: Implemented

## Files

- `ui/src/App.tsx`: status derivation now includes `workspaceFiles.length > 0
  || workspaceDirectories.length > 0`.
- `ui/src/explorer/Explorer.tsx`: extracted reusable `inlineNode`; empty branch
  renders inline input plus `EmptyState` action buttons (`New file`, `New
  folder`); `ModuleTree` consumes `inlineInput={inlineNode}`.
- `docs/features/empty-project-files/*`: this pack.
- `ui/scripts/test-lib.mjs`: source assertions for empty state create buttons,
  inline reuse and ready status condition.
