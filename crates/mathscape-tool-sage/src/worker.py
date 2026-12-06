# Resident SageMath / SymPy JSON-RPC worker for Mathscape (`mathscape-tool-sage`).
#
# Speaks newline-delimited JSON on stdin / _REAL_STDOUT.
# sys.stdout is redirected away from _REAL_STDOUT during startup and every probe
# so stray prints or library banners can never corrupt protocol framing.

import builtins
import importlib
import inspect
import io
import json
import math
import random
import signal
import sys
import time
import traceback

_REAL_STDOUT = sys.stdout
_REAL_STDIN = sys.stdin
sys.stdout = io.StringIO()


def _send(payload):
    _REAL_STDOUT.write(json.dumps(payload, ensure_ascii=False) + "\n")
    _REAL_STDOUT.flush()


# Load backend once at startup.
BACKEND_KIND = None
BACKEND_VERSION = None
BASE_NS = {}
_LATEX_FN = None
_SYMPY_MOD = None
_SAGE_GETARGSPEC = None


def _load_backend():
    global BACKEND_KIND, BACKEND_VERSION, BASE_NS, _LATEX_FN, _SYMPY_MOD, _SAGE_GETARGSPEC
    try:
        import sage.all as sage_all
        from sage.misc.latex import latex as sage_latex
        try:
            from sage.misc.sageinspect import sage_getargspec
            _SAGE_GETARGSPEC = sage_getargspec
        except Exception:
            _SAGE_GETARGSPEC = None

        BACKEND_KIND = "sagemath"
        BACKEND_VERSION = str(sage_all.version())
        _LATEX_FN = sage_latex
        for name in dir(sage_all):
            if not name.startswith("_"):
                try:
                    BASE_NS[name] = getattr(sage_all, name)
                except Exception:
                    pass
        try:
            import sympy as _sp
            _SYMPY_MOD = _sp
        except Exception:
            _SYMPY_MOD = None
        return
    except Exception as sage_err:
        try:
            import sympy as _sp
            _SYMPY_MOD = _sp
            BACKEND_KIND = "sympy_fallback"
            BACKEND_VERSION = f"SymPy {_sp.__version__}"
            _LATEX_FN = _sp.latex
            for name in dir(_sp):
                if not name.startswith("_"):
                    try:
                        BASE_NS[name] = getattr(_sp, name)
                    except Exception:
                        pass
            try:
                import numpy as _np
                BASE_NS["np"] = _np
                BASE_NS["numpy"] = _np
            except Exception:
                pass
            return
        except Exception as sympy_err:
            _send({
                "ready": False,
                "error": f"Failed to import SageMath ({sage_err}) or SymPy ({sympy_err})",
            })
            sys.exit(1)


_load_backend()

# Restricted builtins for isolated `sage.probe` execution.
_ALLOWED_IMPORT_ROOTS = frozenset({
    "math",
    "cmath",
    "fractions",
    "decimal",
    "itertools",
    "functools",
    "collections",
    "operator",
    "statistics",
    "random",
    "numbers",
    "typing",
    "dataclasses",
    "re",
    "json",
    "sympy",
    "numpy",
    "scipy",
    "mpmath",
    "sage",
})


def _safe_import(name, globals=None, locals=None, fromlist=(), level=0):
    root = name.split(".")[0]
    if level != 0 or root not in _ALLOWED_IMPORT_ROOTS:
        raise ImportError(
            f"Importing `{name}` is disallowed inside the read-only Mathscape Sage probe sandbox."
        )
    return builtins.__import__(name, globals, locals, fromlist, level)


_SAFE_BUILTIN_NAMES = (
    "abs", "all", "any", "ascii", "bin", "bool", "bytes", "callable", "chr",
    "complex", "dict", "divmod", "enumerate", "filter", "float", "format",
    "frozenset", "getattr", "hasattr", "hash", "hex", "id", "int",
    "isinstance", "issubclass", "iter", "len", "list", "map", "max", "min",
    "next", "object", "oct", "ord", "pow", "print", "range", "repr",
    "reversed", "round", "set", "slice", "sorted", "str", "sum", "tuple",
    "type", "zip",
    # Common exception types
    "Exception", "ArithmeticError", "AssertionError", "AttributeError",
    "IndexError", "KeyError", "LookupError", "NotImplementedError",
    "OverflowError", "RuntimeError", "StopIteration", "TypeError",
    "ValueError", "ZeroDivisionError",
)

_SAFE_BUILTINS = {k: getattr(builtins, k) for k in _SAFE_BUILTIN_NAMES if hasattr(builtins, k)}
_SAFE_BUILTINS["__import__"] = _safe_import


_FLOAT_TYPE_NAMES = frozenset({
    "float",
    "complex",
    "RealNumber",
    "RealDoubleElement",
    "ComplexNumber",
    "ComplexDoubleElement",
    "Float",
    "float16",
    "float32",
    "float64",
    "float128",
    "complex64",
    "complex128",
})


def _contains_float(obj, depth=0):
    if depth > 6 or obj is None:
        return False
    if isinstance(obj, (bool, int, str, bytes)):
        return False
    tname = type(obj).__name__
    if isinstance(obj, (float, complex)) or tname in _FLOAT_TYPE_NAMES:
        return True
    # Sage matrices / vectors / polynomial rings: check base_ring or entries.
    if hasattr(obj, "base_ring") and callable(obj.base_ring):
        try:
            br_name = type(obj.base_ring()).__name__
            if any(tok in br_name for tok in ("RealField", "RealDouble", "ComplexField", "ComplexDouble")):
                return True
        except Exception:
            pass
    if hasattr(obj, "list") and callable(obj.list) and not isinstance(obj, (list, tuple, dict, set)):
        try:
            items = obj.list()
            if isinstance(items, (list, tuple)) and len(items) <= 256:
                return any(_contains_float(item, depth + 1) for item in items)
        except Exception:
            pass
    if isinstance(obj, (list, tuple, set)):
        return any(_contains_float(item, depth + 1) for item in list(obj)[:256])
    if isinstance(obj, dict):
        return any(_contains_float(v, depth + 1) for v in list(obj.values())[:256])
    # SymPy / Sage symbolic expressions: inspect numeric atoms if available.
    if hasattr(obj, "atoms") and callable(obj.atoms):
        try:
            for atom in list(obj.atoms())[:128]:
                if type(atom).__name__ in _FLOAT_TYPE_NAMES:
                    return True
        except Exception:
            pass
    return False


def _to_latex_str(expr):
    if isinstance(expr, str):
        s = expr.strip()
        if s.startswith("$$") and s.endswith("$$") and len(s) >= 4:
            return s[2:-2].strip()
        if s.startswith("$") and s.endswith("$") and len(s) >= 2:
            return s[1:-1].strip()
        return s
    if _LATEX_FN is not None:
        try:
            return str(_LATEX_FN(expr))
        except Exception:
            pass
    return str(expr)


def _to_json_safe(obj, depth=0):
    if depth > 8:
        return str(obj)
    if obj is None or isinstance(obj, (bool, str)):
        return obj
    if isinstance(obj, int):
        return obj
    if isinstance(obj, float):
        if math.isnan(obj) or math.isinf(obj):
            return str(obj)
        return obj
    # NumPy / Sage integer or real scalars
    tname = type(obj).__name__
    if tname in ("Integer", "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64"):
        try:
            return int(obj)
        except Exception:
            return str(obj)
    if tname in ("RealNumber", "RealDoubleElement", "Float", "float16", "float32", "float64"):
        try:
            val = float(obj)
            return str(obj) if (math.isnan(val) or math.isinf(val)) else val
        except Exception:
            return str(obj)
    if tname == "Rational":
        return str(obj)
    if isinstance(obj, dict):
        return {str(k): _to_json_safe(v, depth + 1) for k, v in obj.items()}
    if isinstance(obj, (list, tuple)):
        return [_to_json_safe(v, depth + 1) for v in obj]
    if hasattr(obj, "tolist") and callable(obj.tolist):
        try:
            return _to_json_safe(obj.tolist(), depth + 1)
        except Exception:
            pass
    if hasattr(obj, "rows") and callable(obj.rows):
        try:
            return [[_to_json_safe(x, depth + 1) for x in row] for row in obj.rows()]
        except Exception:
            pass
    return str(obj)


def _symbolic_equal(lhs, rhs):
    try:
        eq = lhs == rhs
        if isinstance(eq, bool) and eq:
            return True
        try:
            if bool(eq):
                return True
        except Exception:
            pass
    except Exception:
        pass

    # Try exact symbolic difference simplification.
    try:
        diff = lhs - rhs
    except Exception:
        return False

    # Sage matrix / vector
    if hasattr(diff, "apply_map") and callable(diff.apply_map):
        try:
            simplified = diff.apply_map(
                lambda e: e.simplify_full() if hasattr(e, "simplify_full") else e
            )
            if hasattr(simplified, "is_zero") and bool(simplified.is_zero()):
                return True
        except Exception:
            pass
    # SymPy matrix
    if hasattr(diff, "applyfunc") and callable(diff.applyfunc) and _SYMPY_MOD is not None:
        try:
            simplified = diff.applyfunc(_SYMPY_MOD.simplify)
            if getattr(simplified, "is_zero_matrix", False) is True:
                return True
        except Exception:
            pass
    # Sage symbolic expression
    if hasattr(diff, "simplify_full") and callable(diff.simplify_full):
        try:
            if bool(diff.simplify_full() == 0):
                return True
        except Exception:
            pass
    if hasattr(diff, "is_zero") and callable(diff.is_zero):
        try:
            if bool(diff.is_zero()):
                return True
        except Exception:
            pass
    # SymPy expression
    if _SYMPY_MOD is not None:
        try:
            if _SYMPY_MOD.simplify(diff) == 0:
                return True
        except Exception:
            pass
    return False


class _ProbeTimeout(Exception):
    pass


def _format_signature(obj):
    if _SAGE_GETARGSPEC is not None:
        try:
            spec = _SAGE_GETARGSPEC(obj)
            args = list(spec.args or [])
            defaults = list(spec.defaults or [])
            offset = len(args) - len(defaults)
            parts = []
            for idx, arg in enumerate(args):
                if idx >= offset:
                    parts.append(f"{arg}={defaults[idx - offset]!r}")
                else:
                    parts.append(str(arg))
            if spec.varargs:
                parts.append(f"*{spec.varargs}")
            if spec.keywords:
                parts.append(f"**{spec.keywords}")
            return "(" + ", ".join(parts) + ")"
        except Exception:
            pass
    try:
        return str(inspect.signature(obj))
    except Exception:
        return None


def _is_lazy_import(obj):
    return type(obj).__name__ == "LazyImport"


def _doc_entry(name, obj, full_doc=False):
    raw_doc = ""
    try:
        raw_doc = inspect.getdoc(obj) or ""
    except Exception:
        raw_doc = ""
    summary = ""
    for line in raw_doc.splitlines():
        s = line.strip()
        if s:
            summary = s[:220]
            break
    max_len = 2400 if full_doc else 700
    excerpt = raw_doc[:max_len]
    if len(raw_doc) > max_len:
        excerpt = excerpt.rstrip() + "\n... [truncated]"
    try:
        kind = "class" if inspect.isclass(obj) else (
            "module" if inspect.ismodule(obj) else (
                "function" if callable(obj) else type(obj).__name__
            )
        )
    except Exception:
        kind = "object"
    try:
        module = getattr(obj, "__module__", None)
    except Exception:
        module = None
    return {
        "symbol": name,
        "module": module,
        "kind": kind,
        "signature": _format_signature(obj),
        "summary": summary,
        "doc_excerpt": excerpt,
    }


def _resolve_symbol(symbol_path):
    parts = [p for p in symbol_path.strip().split(".") if p]
    if not parts:
        return None
    # 1. Direct lookup in BASE_NS (with optional attribute chain, e.g. Matrix.right_kernel).
    if parts[0] in BASE_NS:
        obj = BASE_NS[parts[0]]
        for attr in parts[1:]:
            if attr.startswith("_"):
                return None
            obj = getattr(obj, attr, None)
            if obj is None:
                return None
        return obj
    # 2. Safe import for explicit sage.* / sympy.* paths.
    if parts[0] in ("sage", "sympy"):
        for split in range(len(parts), 0, -1):
            mod_name = ".".join(parts[:split])
            try:
                mod = importlib.import_module(mod_name)
                obj = mod
                ok = True
                for attr in parts[split:]:
                    if attr.startswith("_"):
                        ok = False
                        break
                    obj = getattr(obj, attr, None)
                    if obj is None:
                        ok = False
                        break
                if ok and obj is not None:
                    return obj
            except Exception:
                continue
    return None


def _handle_docs(req):
    t0 = time.monotonic()
    query = (req.get("query") or "").strip()
    symbol = (req.get("symbol") or "").strip()
    limit = max(1, min(int(req.get("limit") or 8), 20))

    entries = []
    seen = set()

    if symbol:
        try:
            obj = _resolve_symbol(symbol)
            if obj is not None:
                entries.append(_doc_entry(symbol, obj, full_doc=True))
                seen.add(symbol)
        except Exception:
            pass

    if query and len(entries) < limit:
        q_lower = query.lower()
        terms = [tok for tok in q_lower.replace("_", " ").split() if tok]
        scored = []
        for name, obj in BASE_NS.items():
            if name in seen:
                continue
            n_lower = name.lower()
            score = 0
            if name == query:
                score = 120
            elif n_lower == q_lower:
                score = 100
            elif n_lower.startswith(q_lower):
                score = 75
            elif q_lower in n_lower:
                score = 55
            elif terms and all(t in n_lower for t in terms):
                score = 45
            elif not _is_lazy_import(obj):
                try:
                    doc = getattr(obj, "__doc__", None)
                except Exception:
                    doc = None
                if isinstance(doc, str) and doc:
                    head = doc[:320].lower()
                    if q_lower in head:
                        score = 30
                    elif terms and all(t in head or t in n_lower for t in terms):
                        score = 20
            if score > 0:
                scored.append((score, -len(name), name, obj))
        scored.sort(key=lambda item: (-item[0], -item[1], item[2]))
        for _, _, name, obj in scored:
            if len(entries) >= limit:
                break
            try:
                entries.append(_doc_entry(name, obj, full_doc=(len(entries) == 0 and not symbol)))
                seen.add(name)
            except Exception:
                continue

    elapsed_ms = int((time.monotonic() - t0) * 1000)
    return {
        "ok": True,
        "backend_kind": BACKEND_KIND,
        "version": BACKEND_VERSION,
        "entries": entries,
        "elapsed_ms": elapsed_ms,
    }


def _handle_probe(req):
    t0 = time.monotonic()
    code = req.get("code") or ""
    expect_mode = req.get("expect_mode") or "symbolic_exact"
    timeout_ms = int(req.get("timeout_ms") or 15000)
    max_output_bytes = int(req.get("max_output_bytes") or 16384)

    assertions = []
    latex_blocks = {}
    numeric_tables = {}
    scene_payload = [None]
    float_seen = [False]
    diagnostics = []

    def assert_eq(name, lhs, rhs, latex=None):
        if _contains_float(lhs) or _contains_float(rhs):
            float_seen[0] = True
        passed = _symbolic_equal(lhs, rhs)
        rendered = _to_latex_str(latex) if latex is not None else (
            f"{_to_latex_str(lhs)} = {_to_latex_str(rhs)}"
        )
        detail = None if passed else f"lhs={lhs!r}, rhs={rhs!r}"
        assertions.append({
            "name": str(name),
            "passed": bool(passed),
            "latex": rendered,
            "detail": detail,
        })
        return bool(passed)

    def assert_true(name, cond, latex=None):
        if _contains_float(cond):
            float_seen[0] = True
        passed = bool(cond)
        rendered = _to_latex_str(latex) if latex is not None else None
        assertions.append({
            "name": str(name),
            "passed": passed,
            "latex": rendered,
            "detail": None if passed else "condition evaluated to False",
        })
        return passed

    def emit_latex(name, expr):
        if not isinstance(expr, str) and _contains_float(expr):
            float_seen[0] = True
        latex_blocks[str(name)] = _to_latex_str(expr)

    def emit_table(name, data):
        if _contains_float(data):
            float_seen[0] = True
        numeric_tables[str(name)] = _to_json_safe(data)

    def emit_scene_payload(data):
        if _contains_float(data):
            float_seen[0] = True
        scene_payload[0] = _to_json_safe(data)

    def safe_rng(seed=0):
        return random.Random(int(seed))

    sandbox_globals = dict(BASE_NS)
    sandbox_globals["__builtins__"] = _SAFE_BUILTINS
    sandbox_globals["assert_eq"] = assert_eq
    sandbox_globals["assert_true"] = assert_true
    sandbox_globals["emit_latex"] = emit_latex
    sandbox_globals["emit_table"] = emit_table
    sandbox_globals["emit_scene_payload"] = emit_scene_payload
    sandbox_globals["to_latex"] = _to_latex_str
    sandbox_globals["safe_rng"] = safe_rng

    base_keys = set(sandbox_globals.keys())
    stdout_buf = io.StringIO()
    old_stdout = sys.stdout
    sys.stdout = stdout_buf

    prev_handler = None
    alarm_armed = False
    if hasattr(signal, "SIGALRM"):
        def _on_alarm(_signum, _frame):
            raise _ProbeTimeout(f"probe exceeded soft timeout ({timeout_ms} ms)")
        prev_handler = signal.signal(signal.SIGALRM, _on_alarm)
        alarm_secs = max(1, int(math.ceil(timeout_ms / 1000.0)))
        signal.alarm(alarm_secs)
        alarm_armed = True

    status = "ok"
    error_message = None

    try:
        compiled = compile(code, "<sage_probe>", "exec")
        exec(compiled, sandbox_globals, sandbox_globals)
    except _ProbeTimeout as err:
        status = "timeout"
        error_message = str(err)
    except Exception as err:
        status = "runtime_error"
        tb_lines = traceback.format_exception(type(err), err, err.__traceback__)
        # Keep traceback concise and strip internal worker frames.
        filtered = [ln for ln in tb_lines if "<sage_probe>" in ln or ln == tb_lines[-1]]
        error_message = "".join(filtered[-6:]).strip() or f"{type(err).__name__}: {err}"
    finally:
        if alarm_armed:
            signal.alarm(0)
            if prev_handler is not None:
                signal.signal(signal.SIGALRM, prev_handler)
        sys.stdout = old_stdout

    # Scan user-assigned variables for float contamination when symbolic_exact is requested.
    if not float_seen[0]:
        for key, val in sandbox_globals.items():
            if key not in base_keys and not key.startswith("_"):
                if _contains_float(val):
                    float_seen[0] = True
                    break

    if status == "ok" and any(not item["passed"] for item in assertions):
        status = "assertion_failed"

    if expect_mode == "numerical_sample" or float_seen[0]:
        exactness = "numeric_float"
    else:
        exactness = "exact_symbolic"

    if expect_mode == "symbolic_exact" and float_seen[0]:
        diagnostics.append({
            "code": "float_detected_in_symbolic_mode",
            "severity": "warning",
            "message": (
                "Floating-point values were detected during a symbolic_exact probe "
                "(e.g. bare `1/3` produces float in pure Python; use `QQ(1)/QQ(3)` or `Rational(1, 3)`). "
                "Exactness was downgraded to `numeric_float`."
            ),
        })

    raw_stdout = stdout_buf.getvalue()
    encoded_stdout = raw_stdout.encode("utf-8", errors="replace")
    if len(encoded_stdout) > max_output_bytes:
        stdout_excerpt = encoded_stdout[:max_output_bytes].decode("utf-8", errors="ignore") + "\n... [truncated]"
    else:
        stdout_excerpt = raw_stdout

    elapsed_ms = int((time.monotonic() - t0) * 1000)
    return {
        "ok": True,
        "status": status,
        "exactness": exactness,
        "assertions": assertions,
        "structured_outputs": {
            "latex_blocks": latex_blocks,
            "numeric_tables": numeric_tables,
            "scene_payload": scene_payload[0],
        },
        "diagnostics": diagnostics,
        "stdout_excerpt": stdout_excerpt,
        "error_message": error_message,
        "elapsed_ms": elapsed_ms,
    }


_send({
    "ready": True,
    "backend_kind": BACKEND_KIND,
    "version": BACKEND_VERSION,
    "symbol_count": len(BASE_NS),
})

for _raw_line in _REAL_STDIN:
    _line = _raw_line.strip()
    if not _line:
        continue
    try:
        _req = json.loads(_line)
    except Exception as _err:
        _send({"ok": False, "error": f"invalid JSON request: {_err}"})
        continue
    _op = _req.get("op")
    if _op == "shutdown":
        _send({"ok": True, "shutdown": True})
        break
    elif _op == "docs":
        try:
            _send(_handle_docs(_req))
        except Exception as _err:
            _send({"ok": False, "error": f"docs error: {_err}"})
    elif _op == "probe":
        try:
            _send(_handle_probe(_req))
        except Exception as _err:
            _send({"ok": False, "error": f"probe error: {_err}"})
    else:
        _send({"ok": False, "error": f"unknown op: {_op}"})
