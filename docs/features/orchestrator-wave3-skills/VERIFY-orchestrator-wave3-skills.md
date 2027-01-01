# VERIFY — Wave 3 global vs workspace skill resolution

Status: verified by Wave 3 implementation gates (2027-01-02).

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Store schema/tests | `cargo test -p fnscope-store --lib tests::part30 -- --test-threads=1` | 3 passed (CRUD/reconcile, precedence/conflict, promotion gate) |
| Store full suite | `cargo test -p fnscope-store --lib -- --test-threads=1` | recorded by `verify-local.sh` |
| Server workspace tests | `cargo test -p fnscope-server --lib -- --test-threads=1` | recorded by `verify-local.sh` |
| UI build/check/tests | `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`, `npm --prefix ui test` | `UI_CHECK_OK (396 source files)`, 313 UI tests passed |
| Modularity/culture | `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh` | rerun in final gate |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final stack integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI + Tauri install, `bash scripts/check-surfaces.sh` | recorded after merge/install |

## Coverage added

- `tests::part30::global_skills_create_reconcile_disk_edits_and_delete`: global file beside store,
  reconcile disk edit, effective source, update/delete.
- `tests::part30::effective_skills_resolve_project_over_global_with_conflict_provenance`: project
  over global by slug, single winner, conflict provenance, global id lookup.
- `tests::part30::promotion_gate_proposes_approves_updates_rejects_and_preserves_provenance`:
  idempotent proposal, approval with provenance, reject, source-delete exposes global provenance.
- UI `global skills normalize provenance, conflicts and promotion proposals`.
