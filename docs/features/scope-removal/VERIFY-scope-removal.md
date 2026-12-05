# VERIFY — remove scanned repositories from the UI (0.7.0, modal in 0.7.1)

**Status:** 0.7.0 released; the 0.7.1 in-app confirmation patch is gated and released.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **315 passed, 0 failed** (server 50) |
| Server removal test | `cargo test -p fnscope-server removing_a_scope` | 1 passed: `DELETE` deletes the store row and `/api/scopes` is empty |
| UI tests | `npm --prefix ui test` | 7 passed |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (57 source files)` |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; `SERVER_SMOKE_OK`; `OPEN_STORED_SMOKE_OK` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Browser audit

A temporary store was scanned with the two workspace fixtures, served on 127.0.0.1:4311, and opened
in Chrome:

- Both scope cards showed a trash icon and `aria-label="Remove <label>"`.
- Clicking a trash icon opened the in-app **Remove scanned scope?** modal; no browser confirm
  dialog was shown.
- Clicking **Remove scope** in that modal removed the card.
- `/api/scopes` then returned only `beta`.
- The active scope stayed usable and the removal toast appeared.
- No console errors.

The source fixture directories were not touched. The audit used a temporary database.

## Limits

- Manifest/workspace scopes have no remove icon.
- Removing the last scope leaves an empty list and the existing empty/error state.
- The GitHub cache checkout is not deleted; only the store rows are.
- Undo and bulk removal are out of scope.

## Release

- Version `0.7.0`, with the `0.7.1` in-app modal patch; no graph/store schema, invoke default or
  assistant context changed.
- Release runs `47563672026` (0.7.0) and `47565988913` (0.7.1) passed; four archives plus
  `SHA256SUMS` were published for each.
- Linux and Windows checksums matched; both installed binaries report `fnscope 0.7.1`.
- The installed Windows binary opens the in-app confirmation modal from the trash icon; Cancel
  leaves the scope in place.
