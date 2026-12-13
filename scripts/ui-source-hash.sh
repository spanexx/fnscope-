#!/usr/bin/env bash
# Shared source fingerprint for the embedded UI. Sourced by ui/build.sh (to
# stamp ui/dist/index.html) and scripts/check-surfaces.sh (to compare a surface
# against the working tree), so both always agree on what "current" means.
#
# The hash covers ui/src and the ui/index.html template: the exact inputs that
# produce the four assets crates/fnscope-server embeds. It is content-based, so
# it survives checkouts, worktrees and CI rebuilds, where file timestamps lie.

# Prints a 16-character content hash for $1 (the repository root).
fnscope_ui_source_hash() {
  local root="${1:?repository root required}" file
  {
    printf 'fnscope-ui-hash-v1\n'
    while IFS= read -r file; do
      printf 'path:%s\n' "$file"
      cat "$root/$file"
      printf '\n'
    done < <(cd "$root" && find ui/src -type f -print | LC_ALL=C sort)
    cat "$root/ui/index.html"
  } | git -C "$root" hash-object --stdin | cut -c1-16
}

# Prints the build stamp recorded in $1 (an HTML file or a binary that embeds
# one), or nothing when the surface predates the stamp.
fnscope_embedded_ui_stamp() {
  local path="${1:?path required}"
  grep -a -o -m1 'name="fnscope-build" content="[^"]*"' "$path" 2>/dev/null \
    | sed 's/.*content="//; s/"$//' || true
}
