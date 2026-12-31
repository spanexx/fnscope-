# VERIFY - create files and folders in a new empty project

Status: Verified for UI scope

- Source assertions cover `title="No files yet"`, `New file`, `New folder`,
  `openCreate('file')`, reused `inlineInput={inlineNode}`, and App ready status
  for workspace files/directories.
- UI tests/build/check, modularity and culture gates run before commit; full
  workspace gate and surfaces recorded on the integration branch.
