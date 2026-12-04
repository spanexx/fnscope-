# PRD-TRD — GitHub repository and folder URLs (0.6.0)

## Problem

`fnscope scan` and `open` only read local directories. Inspecting a public GitHub repository
requires a manual clone, and a folder inside a repository requires a sparse checkout by hand.

## Goal

A GitHub URL is a source. `fnscope scan <url>` and `fnscope open <url>` fetch the repository into a
private cache, scan it, store it, and serve it like any local project. No flag, no repository code
execution.

## Supported URLs

```text
https://github.com/owner/repo
https://github.com/owner/repo.git
https://github.com/owner/repo/tree/<ref>
https://github.com/owner/repo/tree/<ref>/<folder>
https://github.com/owner/repo/blob/<ref>/<file>
```

- `http://github.com/...` and `www.github.com` are accepted and cloned over HTTPS.
- A `blob` URL maps to the file's containing folder. fnscope scans directories, so the file
  appears inside that folder; a root-level file maps to the repository root.
- Other hosts, missing owner/repo, traversal segments and separator characters are rejected.
- A branch/tag with `/` in its name is not supported in a folder URL; use a simple ref.

## Cache

- Default: `<data dir>/repos`.
  - Windows: `%LOCALAPPDATA%\fnscope\repos`
  - macOS: `~/Library/Application Support/fnscope/repos`
  - Linux: `$XDG_DATA_HOME/fnscope/repos` or `~/.local/share/fnscope/repos`
- `FNSCOPE_CACHE` overrides the root.
- One directory per repository + ref + folder; the key is stable and hashed.
- The cache is not written into the scanned repository.

## Fetch behaviour

- System `git`, no shell:
  - full repo: `git clone --depth 1 <https-url> <cache>`
  - folder: add `--filter=blob:none --sparse`, then `git sparse-checkout set <folder>`
  - ref: add `--branch <ref>` on clone
- Existing cache: `git fetch --depth 1 <url> [ref]`, then
  `git checkout --force --detach FETCH_HEAD`.
- `GIT_TERMINAL_PROMPT=0`; private repos need pre-existing Git credentials.
- 180-second bound; failure or timeout returns a readable error with the useful Git output tail.
- Remote mode serves a snapshot; rerun the URL to refresh. No watcher is started for remote caches.

## CLI integration

- `run_scan` resolves the target before building scan options.
- `run_open` resolves the target before scanning; `--workspace` and stored mode are unchanged.
- Store metadata:
  - display root and label: `owner/repo[/folder]`
  - note: the original URL
  - project root: the cache checkout path
- `fnscope open <url>` serves a single named scope instead of the generic `Default`.
- `fnscope open <url>` with no `--no-watch` prints that the remote source is a snapshot.
- Local paths keep their existing display-root rules.

## Security

- Scanning parses files; it does not execute repository code.
- `--invoke node` remains explicit; default is simulate.
- URL parsing rejects traversal, separators, empty segments and unsupported hosts.
- Git runs without a shell, without a credential prompt, and with a bounded wait.
- No token is stored by fnscope.

## Acceptance criteria

1. A public repository URL scans and stores a project labelled `owner/repo`.
2. A folder URL scans only that folder and labels it `owner/repo/folder`.
3. Re-running refreshes the cache from the remote commit.
4. `fnscope open <url>` serves the named scope and opens the browser.
5. Bad host, blob URL, traversal, missing folder and missing git produce readable errors.
6. Private repositories work with existing Git credentials, without an interactive prompt.
7. No repository code runs during scan or serve.
