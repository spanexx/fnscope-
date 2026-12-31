# IMPL - workspace status-bar icon and compact header crumb

Status: Implemented

## Files

- `ui/src/components/TopBar.tsx`: removed Workspace menu state, dropdown,
  `MessageSquare`/`ChevronDown` imports and `onOpenWorkspace` prop; compacted
  brand-group and separator spacing.
- `ui/src/components/ProvenanceStrip.tsx`: removed Boxes/Layers + Types/Models
  and Plan by patch buttons; added `onOpenWorkspace` icon-only `PanelsTopLeft`
  trigger after `ApiWorkspaceControl` (the earlier speech-bubble icon was
  rejected as not workspace-like).
- `ui/src/App.tsx`: removed TopBar workspace callback; passes status-bar
  `onOpenWorkspace` to open the workspace dialog on Annotations.
- `ui/src/components/ScopeSwitcher.tsx`: compact borderless trigger styling.
- `ui/src/components/BreadcrumbBar.tsx`: compact borderless crumb styling.
- `ui/scripts/test-lib.mjs`: updated source/render assertions for icon-only
  Workspace trigger beside API workspace, removed types/plan status triggers,
  dialog tabs still present, and compact scope/breadcrumb classes.
- `ui/dist/*`: rebuilt bundle stamp.

## Verification

- `npm --prefix ui test`
- `bash ui/build.sh`
- `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`
- `bash scripts/check-culture.sh`
