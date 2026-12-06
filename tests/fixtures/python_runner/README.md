# fnscope Python runner fixture

A tiny project for the live Python harness tests. It is deliberately separate
from `tests/fixtures/python_app`, which is the parser adapter fixture; the two
must not share a top-level module name.

- `runner_app.py` — sync, async, exceptions, unserializable return, environment
  probe, a no-argument class, and a class whose constructor needs an argument.
- `noisy.py` — `print`, `sys.stdout.write` and `os.write(1, ...)`.
- `missing_dep.py` — a module-level import that is not installed.
- `loop.py` — an infinite loop for the timeout path.

The harness imports these files by path; no package installation is needed.
