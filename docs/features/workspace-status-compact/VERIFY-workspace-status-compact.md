# VERIFY - workspace status-bar icon and compact header crumb

Status: Verified for UI scope

- TopBar source/render has no Workspace menu or `onOpenWorkspace` prop.
- ProvenanceStrip render exposes `data-workspace-trigger`,
  `aria-label="Workspace"`, `title="Open project workspace"`, no visible
  `Workspace` label text, no Types/Models or Plan by patch triggers, and places
  the workspace trigger next to `ApiWorkspaceControl`.
- App passes `onOpenWorkspace` opening `openWorkspaceTab('annotations')`; dialog
  still contains Annotations / Types / Models / Plan by patch tabs.
- ScopeSwitcher and BreadcrumbBar source assertions assert `h-6`, 11-11.5px
  text and no bordered/accent pill classes.
- Gates: `npm --prefix ui test`, `bash ui/build.sh`, `npm run check`,
  `check-modularity.sh`, `check-culture.sh`; full workspace gate and surface
  install recorded in the integration ledger.
