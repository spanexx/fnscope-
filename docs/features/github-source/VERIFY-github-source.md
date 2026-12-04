# VERIFY — GitHub repository and folder URLs (0.6.0)

**Status:** implemented and gated. Release publishing is the remaining step.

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
- `.git` suffix accepted; `blob` file URL rejected;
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

## Known limits

- Private repositories need existing Git credentials; there is no token field.
- Branch names containing `/` are not supported in a folder URL.
- Commit URLs, submodules and automatic polling are out of scope.
- Remote mode is a snapshot; rerunning the URL refreshes it.
- Live Node invoke still needs the cache checkout and is never the default.

## Release

Version `0.6.0`, additive to `0.5.3`. No graph/store schema, existing route, invoke default or
assistant context changed. Publishing is pending.
