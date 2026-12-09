# Releasing fnscope

The product is one Rust binary with the React UI embedded. A release is a
version tag; GitHub Actions does the rest.

## Versioning

- The version lives once in `Cargo.toml` (`[workspace.package].version`).
- Releases use SemVer tags: `v0.1.0`, `v0.2.0`, `v1.0.0`.
- A prerelease uses a suffix: `v0.2.0-rc.1`. The release job marks any tag with
  a `-` as a GitHub prerelease.
- `fnscope --version` prints the Cargo version.
- The first public release was **0.1.0**; **0.11.1** (Node view, row JSON explorer, explicit
  input/trace IDs, zoom/pan canvas and near-card hover details) is the current line;
  **0.11.2** is the next patch after it.
## Release notes are mandatory

Every tag **must** ship with `docs/releases/vX.Y.Z.md`, written from
`docs/releases/TEMPLATE.md` and committed before the tag. That file is the GitHub Release
body; auto-generated notes are not used.

Enforcement (all three must pass):

1. `scripts/release.sh` runs `scripts/check-release-notes.sh` and refuses to create the
   tag when the file is missing, empty, too short, or lacks `## What changed`, `## Why`,
   `## Verification`, or still contains template placeholders.
2. CI runs `bash scripts/check-release-notes.sh --all`, so a malformed notes file fails
   before it can reach a tag.
3. The `Release` workflow checks out the tag, re-validates the file and publishes it with
   `body_path`. The Desktop `publish` job runs the same check before attaching installers,
   so a release cannot exist without notes.

Process:

```bash
cp docs/releases/TEMPLATE.md docs/releases/vX.Y.Z.md
# fill What changed / Why / Upgrade notes / Verification, then:
git add docs/releases/vX.Y.Z.md && git commit -m "docs: release notes for vX.Y.Z"
bash scripts/release.sh X.Y.Z
cargo test --workspace
git push origin main --follow-tags
```

`v0.13.0` was backfilled to this format; older tags predate the gate and are left as
published.

## Published releases

The tag is the release. `v0.4.0`, `v0.5.0`, `v0.5.1`, `v0.5.2`, `v0.5.3`, `v0.6.0`,
`v0.6.1`, `v0.6.2`, `v0.6.3`, `v0.7.0`, `v0.7.1`, `v0.8.0`, `v0.9.0`, `v0.10.0`, `v0.11.0`
and `v0.11.1` were
tagged from their release commits, CI and the Release workflow passed, and four
archives plus `SHA256SUMS` were published for each. Those tags already exist, so do
not run the script for them again. `v0.11.2` is the next release on this line.

## Later releases

```bash
bash scripts/release.sh 0.6.0
cargo test --workspace
git push origin main --follow-tags
```

The script updates `Cargo.toml` and the desktop manifest/config/locks, runs `cargo check` to
refresh the root lock, commits `chore(release): vX.Y.Z`, and creates the tag. It refuses to
run without `docs/releases/vX.Y.Z.md` (see the mandatory-notes section above). Run the tests
before pushing if the release commit is more than a version bump.

## What the workflows do

### CI (`.github/workflows/ci.yml`)

Runs on every push to `main` and every pull request:

- rebuilds `ui/dist` and fails if the committed artifacts do not match source;
- runs the UI checks and helper tests;
- runs `cargo fmt --all -- --check` and `cargo test --workspace`;
- checks the desktop crate on Ubuntu 24.04 with WebKitGTK 4.1 (`desktop-check`);
- runs the culture gate;
- builds the release binary on Linux, Windows, macOS Intel and macOS ARM.

### Desktop (`.github/workflows/desktop.yml`)

Runs on a `v*` tag or manual dispatch:

- builds the Tauri installers on Ubuntu 24.04, Windows, macOS Intel and macOS ARM;
- Linux installs WebKitGTK 4.1, AppIndicator, Rsvg, xdo, SSL and patchelf;
- checks the tag against `tauri.conf.json`;
- attaches MSI/NSIS, DMG and deb/AppImage bundles to the same GitHub release.

Installers are currently **unsigned**; Windows signing and macOS notarization are deferred.

### Release (`.github/workflows/release.yml`)

Runs on a `v*` tag:

1. Rebuilds and verifies the embedded UI, and checks that the tag matches
   `Cargo.toml`.
2. Builds natively on each runner - no cross-compilation.
3. Packages each binary with `README.md` and `LICENSE`.
4. Publishes the archives, `SHA256SUMS`, and generated release notes.

## Artifacts

| Target | File |
| --- | --- |
| Windows x64 | `fnscope-<version>-x86_64-pc-windows-msvc.zip` |
| macOS Apple Silicon | `fnscope-<version>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `fnscope-<version>-x86_64-apple-darwin.tar.gz` |
| Linux x64 | `fnscope-<version>-x86_64-unknown-linux-gnu.tar.gz` |

Every archive contains the `fnscope` binary (or `fnscope.exe`), `README.md` and
`LICENSE`.

Desktop installers are published alongside the CLI archives:

| Target | Bundle |
| --- | --- |
| Windows x64 | `.msi` and NSIS `.exe` |
| macOS Apple Silicon | `.dmg` |
| macOS Intel | `.dmg` |
| Linux x64 | `.deb` and `.AppImage` |

## Verify a download

```bash
sha256sum -c SHA256SUMS
```

On macOS use `shasum -a 256 -c SHA256SUMS`. The builds are **unsigned**:

- Windows SmartScreen may warn; choose "More info" then "Run anyway", or verify
  the checksum first.
- macOS quarantines downloaded unsigned binaries; after extracting, run
  `xattr -d com.apple.quarantine fnscope` if Gatekeeper refuses it.
- Linux is a glibc build from Ubuntu 22.04; older/musl-only systems should build
  from source.

## Install channels

0.1.0 ships through GitHub Releases only. Later options, in order of effort:

- **winget** (Windows): a manifest in `microsoft/winget-pkgs`; needs a stable
  installer URL and review.
- **Homebrew** (macOS/Linux): a tap with a formula pointing at the release
  archive + SHA-256.
- **crates.io**: `cargo install fnscope` once the CLI is published; the binary
  builds the UI from the committed `ui/dist`, so no Node is needed.

Add signing/notarization before promoting those channels; the workflow already
packages the archives they need.

## Manual fallback

If the script is unavailable:

```bash
git tag -a v0.1.0 -m "fnscope v0.1.0"
git push origin main --follow-tags
```

The release job enforces that the tag matches `Cargo.toml`, so bump the version
first when it is not the initial release.

## Publishing checklist

- [ ] Working tree clean and `main` up to date.
- [ ] `cargo test --workspace` and the UI checks green.
- [ ] `Cargo.toml` version equals the tag without `v`.
- [ ] `LICENSE` and `README.md` present and current.
- [ ] Tag created; push the branch and tag.
- [ ] GitHub Release shows four archives and `SHA256SUMS`.
- [ ] Download one archive, verify its checksum, run `fnscope --version`.
