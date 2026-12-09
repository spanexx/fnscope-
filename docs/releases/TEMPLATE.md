# fnscope vX.Y.Z — <short headline>

<!-- Copy this file to docs/releases/vX.Y.Z.md before running scripts/release.sh.
     The release notes are mandatory: release.sh refuses to tag without this file,
     CI validates its shape, and the Release/Desktop publish jobs fail if it is missing. -->

## What changed

### <area>
- <user-visible change and the PR/issue it came from>

## Why

Explain the problem this release solves and the decisions behind it. Name trade-offs
and anything intentionally left out.

## Upgrade notes

- <migration, config, or install note; write "None" when nothing changes>

## Verification

- `cargo test --workspace`: <count> passed
- `npm --prefix ui test`: <count> passed
- Simulations: <SIM_OK names>
- Browser/manual checks: <what was exercised>

## Full changelog

https://github.com/spanexx/fnscope-/compare/vPREVIOUS...vX.Y.Z
