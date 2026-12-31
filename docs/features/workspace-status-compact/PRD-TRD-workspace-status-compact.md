# PRD-TRD - workspace status-bar icon and compact header crumb

Status: Implemented

## Behavior

- `TopBar.tsx` has no Workspace menu/control or `onOpenWorkspace` prop. Header
  keeps brand/explorer, File/Edit/View/Help menus, compact ScopeSwitcher, back
  arrow + BreadcrumbBar, ViewSwitcher, assistant/theme tools and window
  controls.
- `ScopeSwitcher.tsx` trigger is a borderless `h-6` inline control with 11.5px
  label, 1px accent dot and 10px chevron; the existing scope dialog is unchanged.
- `BreadcrumbBar.tsx` uses borderless `h-6` mono 11px crumbs with 10px
  chevrons/slashes; the current function picker popover is unchanged.
- `ProvenanceStrip.tsx`:
  - removes `onOpenTypes` / `onOpenPlan` and both standalone buttons;
  - adds optional `onOpenWorkspace?: () => void` rendered as an icon-only 22px
    trigger using the `PanelsTopLeft` workspace icon (`data-workspace-trigger`,
    `aria-label="Workspace"`) immediately after `ApiWorkspaceControl` at the far
    right;
  - disabled when no project/workspace callback.
- `App.tsx` passes `onOpenWorkspace={() => openWorkspaceTab('annotations')}`
  when a compatible project is active; the dialog still shows Annotations,
  Types / Models and Plan by patch tabs.

## Non-goals

- No change to workspace dialog contents or tabs.
- No change to API workspace, Live Operator or Source Control behavior.
- No new menu or fake controls.
