# PRD-TRD - create files and folders in a new empty project

Status: Implemented

## Behavior

- `App.tsx`: status is `ready` when the scope has any workspace file or
  directory even if the graph has zero functions and there are no schemas or
  drafts.
- `Explorer.tsx` empty state: title `No files yet`, description explains that
  goals and skills live as files in the workspace, and when file management is
  available shows `New file` and `New folder` buttons that call `openCreate`.
- Inline `FileInlineInput` is extracted to `inlineNode` and rendered in both
  the empty state and `ModuleTree`, so File-menu/shortcut/right-click creation
  works before any file exists.
- Existing creation APIs and inline validation remain unchanged.
