# VERIFY — hybrid terminal tabs (item 2)

## Commands and real output

- `npm --prefix ui test` → **94 passed, 0 failed** (uiState, takeover gate, gap frame, first-open
  fallback, roving ids, per-session input order).
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (131 source files)`.
- `bash ui/build.sh` → `dist/app.js 1133095`, `dist/app.css 55451`; xterm CSS appended after
  Tailwind; no bundle rewriting.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.

## Implemented

- `@xterm/xterm` 6.0.0 + `@xterm/addon-fit` 0.11.0; no worker addon.
- Tab strip: pinned Cards, PTY sessions with owner/status/close, `+`; PTY default; first open creates
  a user shell; creation failure falls back to Cards with a notice.
- `PtyTerminal`: xterm instance per session, hidden-but-mounted, tail seed then live SSE, onData ->
  input (Ctrl+C = `\x03`), ResizeObserver -> POST resize, status events, takeover on first key.
- `Terminal.tsx` keeps the Cards body mounted and unchanged; Cards-only header actions hidden in PTY.
- `takeover.ts` reports manual user input in agent tabs; AssistantPanel cancels a matching pending
  terminal.send chip.

## Browser evidence

Verified on the final stack at the item-3 head (the tree includes this commit):
- First open created a `bash` PTY tab; typed `echo tab-ok` and saw it live.
- Sent `\x03` and the prompt returned after `sleep 10`.
- Switched to Cards and back; xterm scrollback and prompt survived.
- Closed the tab; `/api/terminal/sessions` was empty and the panel fell back to Cards.
- Assistant `terminal.run` stopped at Allow; the done chip carried a digest; Show Terminal selected
  the agent tab without focusing xterm. Zero console errors.

## Desktop ACL fix (0.14.1 hotfix)

Cards reported `command ... not allowed by ACL` in the installed desktop build: the Tauri
capability only allowed `terminal_run` and `terminal_complete`, while the Cards runner also invokes
`terminal_start`, `terminal_poll` and `terminal_cancel`.

- `apps/desktop/src-tauri/permissions/app.toml` now allows all three.
- `scripts/check-desktop-acl.mjs` compares every `desktopInvoke` name with the Rust
  `#[tauri::command]` list and the allowlist; CI runs it in the Desktop check job.
- `node scripts/check-desktop-acl.mjs` -> `DESKTOP_ACL_OK (7 invoked, 8 registered)`.

## 2026-12-30 — scope cwd and terminal UX simplification

- UI tests cover `scope-cwd` API normalization, scoped session reuse/create on project switch,
  native PTY behavior and the simplified single-row header/Commands label with no suggestion
  popup: `npm --prefix ui test` → 264 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (311 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`.
- Server tests: `cargo fmt --all -- --check`; `cargo test -p fnscope-server terminal_ --
  --test-threads=1` → 8 passed, including
  `terminal_scope_cwd_starts_a_session_in_the_canonical_scope_root` (canonical scope root returned
  by `/scope-cwd`, session starts there, explicit `cwd` overrides, bad/missing scope returns 400).

## Risks

- SSE is live-only; the tail seed can straddle output produced between the fetch and connect.
- Hidden xterm tabs are not fitted until visible; the fit addon is gated on real size.
- Cards remains desktop-only; PTY works in the browser lane.
- No version bump or installer rebuild.

## 2026-12-30 — shortcut copy follow-up

- Browser lane verified the terminal opens in the canonical scope root
  (`tests/fixtures/sample_app`), header is one row, tab reads `Commands`, and no `Cards` text
  or suggestion popup remains. Shortcut help updated to `Clear the Commands terminal log`;
  ui test `266` pass, 0 fail.
