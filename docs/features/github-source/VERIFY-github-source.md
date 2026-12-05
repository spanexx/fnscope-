# VERIFY — GitHub repository and folder URLs (0.6.0–0.6.3)

**Status:** implemented and gated; 0.6.0–0.6.2 released, 0.6.3 resume patch pending.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **313 passed, 0 failed** (parser 176, CLI 41, server 49, store 3, core 23, enrich 11, model 10) |
| Source tests | `cargo test -p fnscope source` | 6 passed: parsing, folder, `.git`, rejection, cache keys, local clone/refresh |
| Public repository | `fnscope scan https://github.com/spanexx/fnscope- --db …` | 1377 functions in 149 files; label `spanexx/fnscope-` |
| Public folder | `fnscope scan https://github.com/spanexx/fnscope-/tree/main/crates/fnscope-cli --db …` | 47 functions in 5 files; label `spanexx/fnscope-/crates/fnscope-cli` |
| `open` URL | `fnscope open <folder URL> --port 4315 --no-watch --db …` | one named `default` scope; 47 functions; UI served |
| Cache | `FNSCOPE_CACHE=/tmp/fnscope-gh-cache` | checkout under `<cache>/<owner>-<repo>-<hash>`, no files written into the source tree |
| Refresh | local Git remote test | second fetch replaced the working file with the new commit |

## URL and safety tests

`crates/fnscope-cli/src/source.rs` covers:

- `https://github.com/owner/repo` -> owner `owner`, repo `repo`;
- `.git` suffix accepted; a `blob` file URL maps to its containing folder;
- `tree/main/src/lib` -> ref `main`, folder `src/lib`;
- other hosts rejected;
- `..` traversal in owner and folder rejected;
- cache keys differ by ref and folder and are stable for the same URL;
- a local Git remote clones, then refreshes to a new commit.

The clone path uses the system `git` without a shell, with `GIT_TERMINAL_PROMPT=0` and a
180-second bound. No repository code runs during scan or serve.

## Manual end-to-end

```text
$ fnscope scan https://github.com/spanexx/fnscope- --db /tmp/fnscope-gh.db
scanned 1377 functions in 149 files
stored 1377 functions in 131 files in /tmp/fnscope-gh.db

$ fnscope projects --db /tmp/fnscope-gh.db
spanexx/fnscope-	1377 fns	131 files	…	/tmp/fnscope-gh-cache/spanexx-fnscope-ee87e976ca95851a
```

Folder URL:

```text
$ fnscope scan https://github.com/spanexx/fnscope-/tree/main/crates/fnscope-cli --db /tmp/fnscope-gh-folder.db
scanned 47 functions in 5 files
stored 47 functions in 5 files in /tmp/fnscope-gh-folder.db
```

`fnscope open` on the same folder URL served one scope labelled
`spanexx/fnscope-/crates/fnscope-cli`, with 47 functions and no console errors.

A file URL from the user's repository:

```text
$ fnscope scan https://github.com/spanexx/meridian/blob/master/frontend/src/app/shell/shell.component.ts --db /tmp/fnscope-meridian.db
scanned 5 functions in 2 files
stored 5 functions in 1 files in /tmp/fnscope-meridian.db
```

The stored label is `spanexx/meridian/frontend/src/app/shell` — the containing folder — because
fnscope scans a source tree rather than a single file.

## Progress output

A pseudo-terminal run showed each stage while cloning the user's repository:

```text
scanning https://github.com/spanexx/abp/tree/main/gateway/src ...
GitHub: cloning spanexx/abp/gateway/src ...
  cloning... 1s
  cloning... 2s
  ...
  selecting folder... 1s
scanned 32 functions in 12 files
stored 32 functions in 11 files in /tmp/fnscope-progress.db
```

The spinner is per-second and only on a terminal. When enrichment is enabled, the same output adds
`enrich: checking N functions; cache hits need no API call` and progress such as
`enrich: 5/32 functions` before the cache/API summary.

Enrichment checkpoints every ten completed misses and on a provider failure. A unit test forces
the second completion to fail and asserts the first entry is already in the cache and the error
says `progress saved`. A rerun therefore starts with cache hits instead of redoing completed work.
The request timeout is 120 seconds.

## Known limits

- Private repositories need existing Git credentials; there is no token field.
- Branch names containing `/` are not supported in a folder URL.
- Commit URLs, submodules and automatic polling are out of scope.
- Remote mode is a snapshot; rerunning the URL refreshes it.
- Live Node invoke still needs the cache checkout and is never the default.

## Release

- `v0.6.0` (repositories and folders) and `v0.6.1` (file URLs) are published on the same base:
  no graph/store schema, existing route, invoke default or assistant context changed.
- CI and Release workflow passed; four archives plus `SHA256SUMS` were published for each.
- Linux and Windows checksums matched; both installed binaries report `fnscope 0.6.1`.
- The installed Windows binary was run with the user's `blob` URL and served the folder scope
  `spanexx/meridian/frontend/src/app/shell`; the browser audit showed 5 functions and no console
  errors.
