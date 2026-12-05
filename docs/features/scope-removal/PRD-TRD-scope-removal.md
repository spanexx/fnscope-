# PRD-TRD — remove scanned repositories from the UI (0.7.0)

## Problem

The **Scanned scopes** popover lists stored projects but offers no way to remove one. Users must
drop to the terminal and remember `fnscope forget`.

## Goal

Each store-backed scope card has a trash icon. Confirming removes that project from SQLite, refreshes
the scope list, and leaves source files and the remote cache on disk.

## API

### `DELETE /api/scopes/{id}`

- `id` must be a valid scope id.
- The scope must exist and be store-backed (`projectRoot`), otherwise `400`.
- A missing store is `503`; a missing project row is `404`.
- Removes the project row and its child rows through the store's existing `forget`.
- Success: `200 {"ok":true,"removed":"<id>"}`.
- Source files and the GitHub cache are untouched.

`ScopeDescriptor` gains:

```json
"removable": true
```

True only when the scope is store-backed. The `/api/scopes` list also hides store-backed scopes
whose project row no longer exists, so a deleted card does not reappear unavailable on refresh.

## UI

- `ScopeSwitcher` shows a trash icon beside the readiness badge for `removable` scopes only.
- The card is a keyboard-operable `role="button"`; the trash icon has its own accessible label and
  stops click propagation.
- Clicking opens an in-app confirmation modal (not the browser `confirm`), naming the scope and
  stating that source files and the remote cache are not deleted.
- While the request is in flight the remove button becomes a spinner and controls are disabled.
- Success shows a toast, reloads the scope list, and selects the first remaining available scope.
- Failure shows the server message in a toast.
- Manifest/workspace scopes have no trash icon.

## Security

- Only whitelisted scope ids are routed; the id is never a filesystem path.
- Removal calls the store with the scope's canonical project root.
- No source tree or cache deletion.
- Existing Host/Origin guard applies.

## Acceptance criteria

1. A stored scope card shows a remove icon; a manifest scope does not.
2. Clicking remove asks for confirmation.
3. Confirming deletes the project row; the card disappears after refresh.
4. The active scope falls back to a remaining scope.
5. The source files and remote cache still exist.
6. Removing a non-store scope or unknown id returns a readable error.
7. The API list no longer includes the removed project.
