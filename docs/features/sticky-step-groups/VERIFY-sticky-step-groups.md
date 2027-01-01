# VERIFY - sticky step groups with tool/action summaries

Status: Verified for UI scope

- Pure `summarizeGroup` tests cover shell/search/file summary ordering, code
  runs + other tools, and thought-only fallback; no `N steps` fallback.
- Source assertion covers sticky top-0 group header and `data-scope-group`.
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`,
  modularity and culture gates run before commit; full workspace gate and
  surface installs on the integration branch.
