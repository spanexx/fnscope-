# VERIFY — terminal output

**Status:** verified on Windows (2026-12-08); installers unsigned.

## Gates

| Gate | Command | Result |
| --- | --- | --- |
| UI build | `bash ui/build.sh` | `dist/app.js` ~537 kB, `dist/app.css` ~42 kB |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (86 source files)` |
| UI tests | `node --test ui/scripts/test-lib.mjs` | **21 passed** |
| Rust | `cargo test --workspace` | **373 passed, 0 failed** |
| Format | root + desktop `cargo fmt -- --check` | clean |
| Desktop target | `cargo check --target x86_64-pc-windows-gnu` | green |

## Browser evidence

- Canvas measured **628 px before and after** opening the terminal; the dock is `position: fixed`
  and does not reflow Story, Split, Raw or Node.
- Terminal dock bottom is 12 px above the provenance footer; the output bottom (630) sits above
  the input top (637). Autocomplete opens upward (list bottom 627 <= input top 637).
- Maximize: the dock moved from `422..662` (240 px, 12 px margins) to `46..674` (628 px, full
  width, directly between header and footer) and restored to the same 240 px panel. The canvas
  stayed **628 px** and the input stayed below the log throughout.
- Browser lane command rendered a **Desktop only** callout with the new formatter, not raw text;
  no console errors.
- Formatter unit tests cover: PowerShell listing rows and dir/file markers, JSON, NDJSON,
  fnscope metrics (deduped to the stored counts), generic aligned tables, error tone, ANSI
  stripping, and suggestion ranking.
- Context autocomplete unit tests cover `cd Vid` → command `cd` with prefix `Vid`, `cd ` → empty
  prefix, `ls Do` → files+dirs, `ls -l`/`echo` → no path context, quoted `"Program Files`, and
  quoting of spaces. UI state tests cover history filtering and the 50-entry cap.
- Persisted history: the last 50 commands are stored with the UI state (theme/scope/etc.) and are
  reused by the next session's suggestions.
- Desktop path completion: `cd ~` moved to the home directory, then `cd Vid` suggested
  `cd Videos/`; Tab completed it and Enter moved into the Videos directory. After restarting the
  app, typing `echo his` suggested `echo history-probe` from persisted history.
- Enter now always runs exactly the typed command; Tab/click accepts a suggestion. This prevents a
  history suggestion from hijacking a complete command such as `cd`.
- Final installer `48039134804`: `cd` with history suggestions visible still ran `cd` (home);
  `cd Vid` showed only `cd Videos/` with a `Tab` hint, and Tab+Enter moved into Videos.
- Maximized-state persistence: `terminalMaximized` is part of the UI state; closing the dock or
  restarting the app keeps the full-workspace view. Verified: after maximize, close/reopen and a
  full app restart both returned the dock at 46..834 with the input focused.
- Focus retention: the prompt is never disabled; after formatting `ls`, `document.activeElement`
  remained the terminal input and `inputDisabled` was false, so typing continues without a click.
- Autocomplete: typing `cl` offered `clear`/`cls`; Tab completed to `clear`; Enter cleared the
  log. `help` rendered the shortcut/command reference with the same key/value and list blocks.
- Snap-to-latest: after 9 entries the log sat at the bottom (scrollTop 814 of 983); after scrolling
  to the top and running one more command it snapped back to the bottom (906 of 1075).
- History opened as a newest-first list of all 10 commands; clicking the oldest jumped the output
  back to it (scrollTop 39), and `clear` returned the log to empty.

## Desktop evidence

- Installed the Windows NSIS bundle from Desktop run `48024372219` (all four jobs green) with the
  `allow-desktop-commands` ACL grant.
- Canvas measured **960 px both closed and open**; the dock is `position: fixed`, 304 px tall, with
  its bottom 12 px above the provenance footer. Input top 735 < output top 760.
- `ls` in the real PowerShell shell produced **one formatted table with 29 rows** and
  NAME / MODIFIED / SIZE / MODE columns; directory rows carry folder markers. It is not raw text.
- `Write-Output '{"ok":true,"count":2}'` produced **one JSON block** with pretty-printed keys.
- A `Start-Sleep -Seconds 6` command produced **zero visible console windows** in the baseline,
  during, and after the run; `CREATE_NO_WINDOW` + hidden PowerShell works.
- The session `cd` output is rendered as a Working directory block with the readable home path;
  the extended `\\?\` prefix is stripped by the final build.
- Final install `48034956894` (bottom input, maximize, status bar) on Windows: canvas **788 px in
  normal and maximized states**; output above the input; maximize moved the dock from 120 px to the
  full 46..834 workspace band; `Start-Sleep -Seconds 4` showed `Running command` in the status bar
  and returned to Local only; a picker scan showed `Scanning folder / setup / 0s → 2s`, then the new
  root/counts. The test scope was removed.
- The previous install `48028557227` confirmed `cl` autocomplete, `clear`, `help`, a 2-row `ls`
  table, snap-to-latest and history jump with the canvas unchanged.
