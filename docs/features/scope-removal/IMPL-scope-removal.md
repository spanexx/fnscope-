# IMPL — remove scanned repositories from the UI (0.7.0)

## Server

`crates/fnscope-server/src/workspace.rs`

- `ScopeDescriptor` gains `removable: bool`; `descriptor()` sets it from `project_root.is_some()`.
- `ScopeRegistry::store()` returns the store handle for removal.
- `ScopeRegistry::project_exists(root)` checks the current store revision.

`crates/fnscope-server/src/lib.rs`

- New `DELETE /api/scopes/{id}` route and `remove_scope` handler.
- Validates the scope id, requires a store-backed scope, runs `Store::forget` on a blocking task,
  and maps missing store/project to `503`/`404`.
- `/api/scopes` skips store-backed scopes whose project row has been removed and falls back to the
  first remaining descriptor for `defaultScope`.
- Tests cover removal, the store row disappearing, and the card list becoming empty.

## UI

`ui/src/lib/types.ts`, `ui/src/api.ts`

- `ScopeDescriptor.removable` and `removeScope(scopeId)`.

`ui/src/components/ScopeSwitcher.tsx`

- Trash icon for removable scopes, independent accessible button, spinner while removing.
- Scope card is now a keyboard-operable `role="button"` rather than a nested-button container.
- `onRemove`/`removingId` props.

`ui/src/components/TopBar.tsx`

- Passes the remove handler and in-flight id through to the switcher.

`ui/src/App.tsx`

- Owns `removingScopeId` and `removeTarget`, calls the API, shows a toast, and reloads the list.
- The confirmation is an in-app modal, not `window.confirm`.
- The existing reload chooses the first available remaining scope.

`ui/src/components/ConfirmDialog.tsx`

- Small accessible dialog with title, body, Cancel and destructive confirm action.
- Focus trap, Escape/overlay cancel, busy spinner, restore focus.
- `ui/dist` rebuilt.

## Decisions

- **Store rows only.** No filesystem deletion from a UI button.
- **Removable flag from the server.** The browser never guesses which scopes are stored.
- **Refresh through the existing list.** The list filters missing projects, so a deleted card does
  not come back as unavailable.
- **Confirmation.** Destructive-for-graph-data action gets a native confirm.
- **Manifest scopes stay.** They have no project row and no delete control.

## Version

`0.7.0`, additive to `0.6.3`. No graph/store schema, invoke default or assistant context changed.
