#!/usr/bin/env python3
"""fnscope Python harness: load one target, call one function, emit one JSON object.

The generated runner owns stdout. Everything the target prints is captured at the
file-descriptor level, so ``print``, ``sys.stdout.write`` and ``os.write(1, ...)``
all land in the trace instead of corrupting the envelope. The final object is
written to a duplicate of the original stdout and the process exits with
``os._exit`` so atexit handlers or background threads cannot append to it.
"""

import argparse
import ast
import asyncio
import dataclasses
import datetime
import importlib
import importlib.util
import inspect
import json
import os
import sys
import threading
import traceback

# Keep the stdout trace small enough that the envelope stays under the Rust cap.
STDOUT_TRACE_LIMIT = 16 * 1024
TRACEBACK_LIMIT = 8 * 1024


class NonSerializable(Exception):
    """Raised when the return value cannot be represented as strict JSON."""


def _reject(value):
    """Make an unknown object fail loudly instead of silently stringifying it."""
    raise TypeError(f"object of type {type(value).__name__} is not JSON serializable")


def json_default(value):
    """Serialize common Python values (dataclasses/dates/sets) instead of rejecting them."""
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return dataclasses.asdict(value)
    if isinstance(value, (datetime.datetime, datetime.date, datetime.time)):
        return value.isoformat()
    if isinstance(value, (set, frozenset)):
        return list(value)
    if isinstance(value, bytes):
        return value.decode("utf-8", "replace")
    _reject(value)


def emit(payload, stream_fd):
    """Write exactly one JSON object to the original stdout and exit immediately."""
    data = json.dumps(
        payload, ensure_ascii=False, allow_nan=False, default=json_default
    ).encode("utf-8")
    try:
        os.write(stream_fd, data)
    except OSError:
        # The target closed our saved descriptor; the restored fd 1 is the fallback.
        try:
            os.write(1, data)
        except OSError:
            pass
    try:
        os.close(stream_fd)
    except OSError:
        pass
    os._exit(0)


def module_name(path, root):
    """Derive a dotted module name when the file sits under the project root."""
    try:
        relative = os.path.relpath(path, root)
    except ValueError:
        relative = os.path.basename(path)
    if relative.startswith(".."):
        relative = os.path.basename(path)
    if relative.endswith(".py"):
        relative = relative[:-3]
    parts = [part for part in relative.replace("\\", "/").split("/") if part]
    if parts and parts[-1] == "__init__":
        parts = parts[:-1]
    if parts and all(part.isidentifier() for part in parts):
        return ".".join(parts)
    return os.path.splitext(os.path.basename(path))[0]


def add_import_paths(root, module_path):
    """Put the project root, a conventional src/ root and the file directory on sys.path."""
    candidates = [root, os.path.join(root, "src"), os.path.dirname(module_path)]
    for candidate in reversed(candidates):
        if candidate and os.path.isdir(candidate) and candidate not in sys.path:
            sys.path.insert(0, candidate)


def module_level_imports(tree):
    """Yield only runtime imports at module scope; guarded imports stay the module's choice."""
    for node in tree.body:
        if isinstance(node, ast.Import):
            for alias in node.names:
                yield alias.name
        elif isinstance(node, ast.ImportFrom):
            if node.level == 0 and node.module:
                yield node.module


def importable(name):
    """Reports whether the top-level package can be located without importing it."""
    try:
        return importlib.util.find_spec(name.split(".")[0]) is not None
    except (ImportError, AttributeError, ValueError):
        return False


def ast_has_class(tree, name):
    """Best-effort static check for a top-level class declaration."""
    return any(isinstance(node, ast.ClassDef) and node.name == name for node in tree.body)


def ast_has_function(tree, name, class_name=""):
    """Best-effort static check for a def, a method, or Class.method."""
    if class_name:
        method = name.rsplit(".", 1)[-1]
        for node in tree.body:
            if isinstance(node, ast.ClassDef) and node.name == class_name:
                return any(
                    isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef))
                    and child.name == method
                    for child in node.body
                )
        return False

    if "." not in name:
        for node in tree.body:
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                if node.name == name:
                    return True
        for node in tree.body:
            if isinstance(node, ast.ClassDef):
                for child in node.body:
                    if isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef)):
                        if child.name == name:
                            return True
        return False

    body = tree.body
    for part in name.split("."):
        found = None
        for node in body:
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                if node.name == part:
                    found = node
                    break
        if found is None:
            return False
        body = getattr(found, "body", [])
    return True


def preflight(args):
    """Check runtime facts without importing the target module."""
    path = args.module
    if not os.path.isfile(path):
        return {"ok": False, "error": f"module file not found: {path}"}
    try:
        with open(path, "r", encoding="utf-8") as handle:
            source = handle.read()
    except OSError as exc:
        return {"ok": False, "error": f"cannot read module: {exc}"}
    try:
        tree = ast.parse(source, filename=path)
    except SyntaxError as exc:
        return {
            "ok": False,
            "error": f"syntax error in {os.path.basename(path)}: {exc}",
        }

    add_import_paths(args.root, path)
    label = module_name(path, args.root)
    for imported in module_level_imports(tree):
        if not importable(imported):
            return {
                "ok": False,
                "error": f"module '{label}' imports '{imported}', which is not installed",
                "missing": imported.split(".")[0],
            }

    warnings = []
    if args.class_name:
        method = args.function.rsplit(".", 1)[-1]
        if not ast_has_class(tree, args.class_name):
            warnings.append(
                f"class '{args.class_name}' was not found by static analysis; execution will decide"
            )
        elif not ast_has_function(tree, args.function, args.class_name):
            warnings.append(
                f"method '{args.class_name}.{method}' was not found by static analysis; execution will decide"
            )
    elif not ast_has_function(tree, args.function):
        warnings.append(
            f"function '{args.function}' was not found by static analysis; execution will decide"
        )
    return {"ok": True, "error": None, "warnings": warnings}


def load_module(path, root):
    """Import the target by package name when possible, otherwise by file location."""
    name = module_name(path, root)
    add_import_paths(root, path)

    if name:
        try:
            module = importlib.import_module(name)
            module_file = getattr(module, "__file__", None)
            if module_file and os.path.realpath(module_file) == os.path.realpath(path):
                return module
        except Exception:
            # The file-location fallback below produces the real error, including
            # a missing dependency, with the target's own traceback.
            pass

    spec = importlib.util.spec_from_file_location(name or "fnscope_target", path)
    if spec is None or spec.loader is None:
        raise ImportError(f"cannot load module from {path}")
    module = importlib.util.module_from_spec(spec)
    if name and "." in name:
        module.__package__ = name.rsplit(".", 1)[0]
    sys.modules[name or spec.name] = module
    spec.loader.exec_module(module)
    return module


def resolve_function(module, name, class_name="", receiver_args=None):
    """Resolve a callable, binding a class receiver when the target is a method.

    An explicit class name wins. Otherwise a dotted ``Class.method`` is used, and
    a bare method name is retried as a unique method on a class in this module.
    """
    if class_name:
        try:
            owner = getattr(module, class_name)
        except AttributeError as exc:
            raise AttributeError(
                f"class '{class_name}' was not found in module '{module.__name__}'"
            ) from exc
        if not inspect.isclass(owner):
            raise TypeError(
                f"'{class_name}' is not a class in module '{module.__name__}'"
            )
        method = name.rsplit(".", 1)[-1]
        return bind_method(owner, method, f"{class_name}.{method}", receiver_args)

    parts = name.split(".")
    if len(parts) == 2:
        owner = getattr(module, parts[0], None)
        if inspect.isclass(owner):
            return bind_method(owner, parts[1], name, receiver_args)

    target = module
    try:
        for part in parts:
            target = getattr(target, part)
    except AttributeError:
        if len(parts) == 1:
            resolved = resolve_unique_method(module, name, receiver_args)
            if resolved is not None:
                return resolved
        raise

    if not callable(target):
        raise TypeError(f"target '{name}' is not callable")
    return target


def resolve_unique_method(module, name, receiver_args=None):
    """Find one method by bare name when the manifest does not carry its class."""
    matches = []
    for value in vars(module).values():
        if not inspect.isclass(value) or getattr(value, "__module__", None) != module.__name__:
            continue
        try:
            raw = inspect.getattr_static(value, name)
        except AttributeError:
            continue
        if inspect.isfunction(raw) or isinstance(raw, (staticmethod, classmethod)):
            matches.append(value)

    if not matches:
        return None
    if len(matches) > 1:
        owners = ", ".join(owner.__name__ for owner in matches)
        raise TypeError(
            f"method '{name}' is defined on multiple classes ({owners}); "
            "the manifest does not name the receiver"
        )
    return bind_method(matches[0], name, name, receiver_args)


def bind_method(owner, method_name, display_name, receiver_args):
    """Return a callable bound to a receiver, or the static/class method itself."""
    try:
        raw = inspect.getattr_static(owner, method_name)
    except AttributeError as exc:
        raise AttributeError(
            f"class '{owner.__name__}' has no method '{method_name}'"
        ) from exc

    if isinstance(raw, (staticmethod, classmethod)):
        return getattr(owner, method_name)
    if inspect.isfunction(raw):
        receiver = construct_receiver(owner, display_name, receiver_args)
        return getattr(receiver, method_name)

    target = getattr(owner, method_name)
    if callable(target):
        return target
    raise TypeError(f"target '{display_name}' is not callable")


def construct_receiver(owner, display_name, receiver_args):
    """Instantiate a receiver, using constructor JSON when supplied."""
    try:
        if receiver_args is None:
            return owner()
        if isinstance(receiver_args, dict):
            try:
                signature = inspect.signature(owner.__init__)
            except (TypeError, ValueError):
                signature = None
            if signature is not None:
                # Bind first so a missing or extra constructor argument is named
                # before any constructor side effect runs.
                signature.bind(None, **receiver_args)
            return owner(**receiver_args)
        return owner(receiver_args)
    except Exception as exc:
        raise TypeError(
            f"cannot construct {owner.__name__} to call {display_name}: {exc}"
        ) from exc


def call_function(fn, args, params):
    """Bind named JSON arguments with the manifest's parameter names as a guide."""
    if isinstance(args, dict):
        bound = None
        try:
            bound = inspect.signature(fn).bind(**args)
        except TypeError:
            bound = None
        if bound is not None:
            result = fn(*bound.args, **bound.kwargs)
        elif len(params) == 1:
            result = fn(args.get(params[0], args))
        else:
            result = fn(**args)
    else:
        result = fn(args)

    if inspect.isawaitable(result):
        result = asyncio.run(result)
    return result


class Capture:
    """Drain fd 1 into a bounded memory buffer while the target runs."""

    def __init__(self, limit):
        self.limit = max(0, int(limit))
        self.buffer = bytearray()
        self.truncated = False
        self.read_fd, self.write_fd = os.pipe()
        self.thread = None

    def start(self):
        os.dup2(self.write_fd, 1)
        if self.write_fd != 1:
            os.close(self.write_fd)
        self.thread = threading.Thread(target=self._drain, daemon=True)
        self.thread.start()

    def _drain(self):
        while True:
            try:
                chunk = os.read(self.read_fd, 65536)
            except OSError:
                break
            if not chunk:
                break
            room = self.limit - len(self.buffer)
            if room > 0:
                self.buffer.extend(chunk[:room])
                if len(chunk) > room:
                    self.truncated = True
            else:
                self.truncated = True

    def stop(self, saved_fd):
        try:
            os.dup2(saved_fd, 1)
        except OSError:
            pass
        if self.thread is not None:
            self.thread.join(0.25)
        try:
            os.close(self.read_fd)
        except OSError:
            pass
        text = bytes(self.buffer).decode("utf-8", "replace")
        if self.truncated:
            text += f"\n[fnscope] stdout truncated at {self.limit} bytes"
        return text


def bounded_traceback():
    """Keep the tail, where the actual exception lives."""
    text = traceback.format_exc()
    if len(text) > TRACEBACK_LIMIT:
        text = text[-TRACEBACK_LIMIT:]
    return text


def apply_limits(max_memory, timeout_ms):
    """Best-effort address-space and CPU ceilings on platforms with resource limits."""
    try:
        import resource
    except ImportError:
        return
    try:
        soft, hard = resource.getrlimit(resource.RLIMIT_AS)
        ceiling = max_memory if hard == resource.RLIM_INFINITY else min(max_memory, hard)
        if ceiling > 0:
            resource.setrlimit(resource.RLIMIT_AS, (ceiling, hard))
    except (ValueError, OSError):
        pass
    try:
        cpu = max(1, (int(timeout_ms) + 999) // 1000 + 1)
        _, hard = resource.getrlimit(resource.RLIMIT_CPU)
        resource.setrlimit(resource.RLIMIT_CPU, (cpu, hard))
    except (ValueError, OSError):
        pass


def read_json_file(path, default):
    """Arguments and parameter names arrive as file paths, never shell text."""
    if not path:
        return default
    with open(path, "r", encoding="utf-8") as handle:
        return json.load(handle)


def read_calls(path):
    """Loads a stateful method sequence, rejecting an empty/invalid payload."""
    if not path:
        return None
    try:
        parsed = read_json_file(path, None)
    except (OSError, ValueError) as exc:
        raise ValueError(f"invalid calls JSON: {exc}") from exc
    if not isinstance(parsed, list) or not parsed:
        raise ValueError("calls must be a non-empty array")
    return parsed


def sequence_owner(module, class_name, function_name, calls):
    """Finds the class for a stateful sequence by explicit name, qualifier or unique method."""
    if class_name:
        owner = getattr(module, class_name, None)
        if not inspect.isclass(owner):
            raise AttributeError(
                f"class '{class_name}' was not found in module '{module.__name__}'"
            )
        return owner
    if "." in function_name:
        owner_name = function_name.rsplit(".", 1)[0]
        owner = getattr(module, owner_name, None)
        if not inspect.isclass(owner):
            raise AttributeError(
                f"class '{owner_name}' was not found in module '{module.__name__}'"
            )
        return owner
    method = str((calls[0] or {}).get("method") or "").strip()
    if not method:
        raise ValueError("every call needs a method")
    matches = []
    for value in vars(module).values():
        if not inspect.isclass(value) or getattr(value, "__module__", None) != module.__name__:
            continue
        if callable(getattr(value, method, None)):
            matches.append(value)
    if not matches:
        raise AttributeError(f"class export not found for method: {method}")
    if len(matches) > 1:
        names = ", ".join(owner.__name__ for owner in matches)
        raise TypeError(
            f"method '{method}' is defined on multiple classes ({names}); "
            "the request does not name the class"
        )
    return matches[0]


def run_stateful(module, class_name, function_name, receiver_args, calls):
    """Constructs one receiver and runs the requested method sequence on it."""
    owner = sequence_owner(module, class_name or "", function_name, calls)
    display = f"{owner.__name__}.{calls[0].get('method')}"
    receiver = construct_receiver(owner, display, receiver_args)
    steps = []
    for call in calls:
        call = call if isinstance(call, dict) else {}
        method = str(call.get("method") or "").strip()
        if not method:
            steps.append({"method": "", "ok": False, "error": "every call needs a method"})
            break
        target = getattr(receiver, method, None)
        if not callable(target):
            target = getattr(owner, method, None)
        if not callable(target):
            steps.append(
                {
                    "method": method,
                    "ok": False,
                    "error": f"class '{owner.__name__}' has no method '{method}'",
                }
            )
            break
        call_args = call.get("args")
        if call_args is None:
            call_args = {}
        try:
            result = call_function(target, call_args, [])
            json.dumps(result, ensure_ascii=False, allow_nan=False, default=json_default)
        except Exception as exc:
            steps.append(
                {
                    "method": method,
                    "ok": False,
                    "error": f"{type(exc).__name__}: {exc}",
                }
            )
            break
        steps.append({"method": method, "ok": True, "data": None if result is None else result})
    final_state = {}
    try:
        raw_state = vars(receiver)
    except TypeError:
        raw_state = {}
    for key, value in raw_state.items():
        if str(key).startswith("_"):
            continue
        try:
            json.dumps(value, ensure_ascii=False, allow_nan=False, default=json_default)
            final_state[key] = value
        except (TypeError, ValueError):
            final_state[key] = repr(value)
    ok = all(step["ok"] for step in steps)
    error = next((step.get("error") for step in steps if not step["ok"]), None)
    return {
        "ok": ok,
        "data": {"steps": steps, "finalState": final_state},
        "error": error,
    }


def run(args):
    """Import, call and emit; every failure becomes a clean envelope."""
    saved_fd = os.dup(1)
    capture = Capture(min(int(args.max_output), STDOUT_TRACE_LIMIT))
    envelope = {"ok": False, "data": None, "error": None, "trace": {}}

    apply_limits(int(args.max_memory), int(args.timeout_ms))
    capture.start()
    try:
        module = load_module(args.module, args.root)
        receiver_args = read_json_file(args.receiver, None)
        calls = read_calls(args.calls)
        if calls is not None:
            outcome = run_stateful(
                module, args.class_name or "", args.function, receiver_args, calls
            )
            envelope["ok"] = outcome["ok"]
            envelope["data"] = outcome["data"]
            envelope["error"] = outcome["error"]
        else:
            fn = resolve_function(module, args.function, args.class_name or "", receiver_args)
            params = read_json_file(args.params, [])
            call_args = read_json_file(args.args, {})
            result = call_function(fn, call_args, params)

            try:
                json.dumps(result, ensure_ascii=False, allow_nan=False, default=json_default)
            except (TypeError, ValueError) as exc:
                raise NonSerializable(str(exc)) from exc

            envelope["ok"] = True
            envelope["data"] = result
    except ModuleNotFoundError as exc:
        label = module_name(args.module, args.root)
        missing = exc.name or "unknown"
        envelope["error"] = (
            f"module '{label}' imports '{missing}', which is not installed"
        )
        envelope["trace"]["exception"] = {
            "status": "raised",
            "output": bounded_traceback(),
        }
    except NonSerializable as exc:
        envelope["error"] = f"return value is not JSON-serializable: {exc}"
        envelope["trace"]["exception"] = {
            "status": "raised",
            "output": bounded_traceback(),
        }
    except BaseException as exc:
        envelope["error"] = f"{type(exc).__name__}: {exc}"
        envelope["trace"]["exception"] = {
            "status": "raised",
            "output": bounded_traceback(),
        }
    finally:
        stdout = capture.stop(saved_fd)
        if stdout:
            envelope["trace"]["stdout"] = {
                "status": "stdout",
                "output": stdout,
            }
        emit(envelope, saved_fd)


def build_parser():
    """One parser for both phases; the Rust side always passes explicit paths."""
    parser = argparse.ArgumentParser(description="fnscope Python harness")
    sub = parser.add_subparsers(dest="mode", required=True)

    check = sub.add_parser("preflight")
    check.add_argument("--module", required=True)
    check.add_argument("--root", required=True)
    check.add_argument("--function", required=True)
    check.add_argument("--class-name", default="")

    execute = sub.add_parser("run")
    execute.add_argument("--module", required=True)
    execute.add_argument("--root", required=True)
    execute.add_argument("--function", required=True)
    execute.add_argument("--class-name", default="")
    execute.add_argument("--receiver", default="")
    execute.add_argument("--calls", default="")
    execute.add_argument("--args", default="")
    execute.add_argument("--params", default="")
    execute.add_argument("--max-output", type=int, default=262144)
    execute.add_argument("--max-memory", type=int, default=536870912)
    execute.add_argument("--timeout-ms", type=int, default=5000)
    return parser


def main():
    """Dispatch preflight or run and always exit through `emit`."""
    args = build_parser().parse_args()
    if args.mode == "preflight":
        emit(preflight(args), os.dup(1))
    else:
        run(args)


if __name__ == "__main__":
    main()
