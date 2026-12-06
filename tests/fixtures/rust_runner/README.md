# fnscope Rust runner fixture

Used only by `runner::rust` tests.

- `add` — public `i64` function.
- `shout` — `println!` output that must become `trace.stdout`.
- `flag` — bool in and out.
- `hidden` — private, preflight must refuse it.
- `bad` — `Vec<i64>` parameter, unsupported.
- `later` — `async fn`, unsupported.
- `generic` — generic function, unsupported.
- `boom` — panics, must return `ok:false`.
- `spin` — infinite loop, must hit the runtime deadline.

The harness is a temporary crate with a path dependency on this one.
