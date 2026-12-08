# VERIFY — terminal output

**Status:** browser and unit gates green; Windows installer check pending.

## Gates

| Gate | Command | Result |
| --- | --- | --- |
| UI build | `bash ui/build.sh` | `dist/app.js` ~537 kB, `dist/app.css` ~42 kB |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (86 source files)` |
| UI tests | `node --test ui/scripts/test-lib.mjs` | **19 passed** |
| Rust | `cargo test --workspace` | **373 passed, 0 failed** |
| Format | root + desktop `cargo fmt -- --check` | clean |
| Desktop target | `cargo check --target x86_64-pc-windows-gnu` | green |

## Browser evidence

- Canvas measured **628 px before and after** opening the terminal; the dock is `position: fixed`
  and does not reflow Story, Split, Raw or Node.
- Terminal dock bottom is 12 px above the provenance footer; input top (467) is above output top
  (492); the input stays visible while output scrolls.
- Browser lane command rendered a **Desktop only** callout with the new formatter, not raw text;
  no console errors.
- Formatter unit tests cover: PowerShell listing rows and dir/file markers, JSON, NDJSON,
  fnscope metrics (deduped to the stored counts), generic aligned tables, error tone, ANSI
  stripping.

## Desktop check (to complete)

- Install the next Windows bundle and verify `ls` renders as a table, JSON renders as a JSON
  block, the canvas height is unchanged with the dock open, the input is above the output, and no
  console window flashes while a command runs.
