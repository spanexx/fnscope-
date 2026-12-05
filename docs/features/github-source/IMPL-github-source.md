# IMPL — GitHub repository and folder URLs (0.6.0)

## New module

`crates/fnscope-cli/src/source.rs`

- `GithubSource::parse` handles repo, `.git`, `tree/<ref>`, `tree/<ref>/<folder>`, query/fragment
  stripping and host checks.
- Validation rejects empty/traversal owner, repo and folder segments, separators, whitespace and
  unsafe refs. A `blob` file URL maps to its containing folder (repository root for a root file).
- `cache_key` combines a readable owner/repo slug with an FNV-1a hash of clone URL + ref + folder.
- `cache_root` uses `FNSCOPE_CACHE`, else the data directory beside the selected DB, else the
  per-user data directory, and appends `repos`.
- `clone_checkout` runs `git clone --depth 1`, adding `--filter=blob:none --sparse` and
  `--branch <ref>` when needed.
- `fetch_checkout` fetches the URL/ref then checks out `FETCH_HEAD` detached.
- `ensure_checkout` sets the sparse folder after both clone and refresh, and returns the cache
  directory.
- `run_git` uses no shell, `GIT_TERMINAL_PROMPT=0`, piped output and a 180-second bound; failures
  include the useful tail of stderr.
- `resolve` returns `ResolvedSource { scan_dir, display_root, label, note, remote }`. Local paths
  keep today's display-root rules.

## CLI

`crates/fnscope-cli/src/main.rs`

- `run_scan` resolves the target before `build_options` and passes the source display root, label
  and note into `scan_into_store`.
- `run_open` resolves a target after the stored/workspace branches, scans the checkout, and passes
  the same metadata to `scan_into_store`.
- Remote opens use `WorkspaceConfig::single_store_labeled` so the top bar and scope list show
  `owner/repo[/folder]` rather than `Default`.
- Remote mode prints a snapshot notice and does not start the file watcher.
- The CLI prints stages: `scanning <target>`, `GitHub: cloning/refreshing …`, a per-second
  spinner while Git runs, `scanned N functions in M files`, `enrich: checking N functions`,
  `enrich: done/total functions`, and `stored …`.
- Enrichment checkpoints the cache every ten completed misses and whenever the provider fails, so
  a timeout or restart resumes from the completed entries. The HTTP timeout is 120 seconds.
- Local `open <path>` behavior is unchanged.

## Server

`crates/fnscope-server/src/workspace.rs`

- Added `WorkspaceConfig::single_store_labeled(...)`; `single_store` delegates with `Default`/`.`.
- No route, schema or scope loading change.

## Culture

`scripts/check-culture.sh` maps `crates/fnscope-cli/src/source.rs` to `docs/features/github-source`
and keeps the rest of the CLI mapped to the base pack.

## Decisions

- **URL is the prompt, not a flag.** This is the under-the-hood path the user asked for.
- **System git, not a new Rust Git dependency.** Shallow/sparse clones are a small command surface
  and use the user's existing credentials.
- **Private cache, never the project tree.** The scanned repository stays untouched.
- **Named scope.** A URL should be recognizable in the switcher; the cache path is not UI data.
- **Snapshot semantics.** Remote caches are refreshed by rerunning the URL; no polling or watcher.
- **No execution.** Parsing remote files is safe; live Node invoke remains an explicit choice.

## Version

`0.6.0`, additive to `0.5.3`. No graph/store schema, existing route, invoke default or assistant
context changed. Local paths remain the default path.
