# fnscope Node runner fixture

Used only by `runner::node` tests.

- `greet` — top-level function.
- `Counter` — stateful constructor and an instance method, plus a static method.
- `NeedsFactor` — constructor that throws when its factor is missing.
- `Alpha` / `Beta` — share `run` to exercise class-name disambiguation.
- `shout` — writes to stdout through `console.log` and `process.stdout.write`.
