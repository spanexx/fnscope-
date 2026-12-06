# fnscope Go runner fixture

Used only by `runner::go` tests.

- `Add` — exported, grouped `int` parameters.
- `Noisy` — `fmt.Println` output that must become `trace.stdout`.
- `Flag` — bool in and out.
- `Big` — int64 in and out.
- `hidden` — unexported, preflight must refuse it.
- `Bad` — `map[string]int` parameter, unsupported by the harness.
- `Boom` — panics, must return `ok:false`.
- `Spin` — infinite loop, must hit the server deadline.
