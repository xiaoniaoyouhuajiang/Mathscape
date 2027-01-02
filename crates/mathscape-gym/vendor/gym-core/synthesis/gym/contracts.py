"""Exact data contracts, canonical rational/seed parsing, and SHA-256 helpers for `gym/1`.

Strict rules (shared between Python core and Rust Desktop host):
- Raw file / blob digests use `sha256:<64 lowercase hex>` computed directly on raw UTF-8 bytes.
- Semantic / canonical JSON digests are explicitly separate from raw byte digests.
- Exact mathematical fields forbid floats and bools; rationals use reduced positive-denominator
  strings (`"0"` for zero, `"-3/2"`, `"5"`).
- Large seeds are decimal strings representing unsigned 64-bit integers (`0 <= seed <= 2^64 - 1`).
"""
from fractions import Fraction as Q
import hashlib
import importlib.metadata
import importlib.util
import json
import platform
import re
import sys

PROTOCOL_VERSION = "gym/1"
PROTOCOL_MAJOR = 1
CORE_VERSION = "0.1.0"
POLICY_VERSION = "gate-a/1"

DEFAULT_MAX_FRAME_BYTES = 1024 * 1024  # 1 MiB
MIN_MAX_FRAME_BYTES = 16 * 1024  # 16 KiB
U64_MAX = (1 << 64) - 1

_RATIONAL_RE = re.compile(r"^-?(?:0|[1-9][0-9]*)(?:/[1-9][0-9]*)?$")
_U64_DEC_RE = re.compile(r"^(?:0|[1-9][0-9]{0,19})$")


class GymError(ValueError):
    """Structured error carrying a stable machine-readable reason_code."""

    def __init__(self, code: str, message: str = ""):
        super().__init__(message or code)
        self.code = code
        self.message = message or code


def require(condition: bool, code: str, message: str = "") -> None:
    if not condition:
        raise GymError(code, message or code)


def sha256_bytes(raw: bytes) -> str:
    """Compute canonical `sha256:<64 lowercase hex>` directly on raw bytes."""
    require(isinstance(raw, (bytes, bytearray)), "invalid_bytes")
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def canonical_json_bytes(obj) -> bytes:
    """Deterministic UTF-8 canonical JSON encoding for semantic/canonical hashing."""
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")


def canonical_digest(obj) -> str:
    return sha256_bytes(canonical_json_bytes(obj))


def strict_loads(text: str):
    """Strict JSON decode rejecting duplicate keys and non-finite numbers (NaN/Infinity)."""
    def _unique_pairs(pairs):
        out = {}
        for k, v in pairs:
            if k in out:
                raise GymError("duplicate_key", f"duplicate JSON key: {k!r}")
            out[k] = v
        return out

    def _reject_constant(token):
        raise GymError("nonfinite_number", f"non-finite JSON constant: {token}")

    try:
        return json.loads(text, object_pairs_hook=_unique_pairs, parse_constant=_reject_constant)
    except GymError:
        raise
    except (ValueError, TypeError, RecursionError, OverflowError) as exc:
        raise GymError("invalid_json", str(exc)) from exc


def reject_floats(obj, path: str = "$") -> None:
    """Recursively reject floating-point numbers inside exact mathematical payloads."""
    if isinstance(obj, float):
        raise GymError("float_forbidden", f"floating-point value forbidden at {path}")
    if isinstance(obj, dict):
        for k, v in obj.items():
            reject_floats(v, f"{path}.{k}")
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            reject_floats(v, f"{path}[{i}]")


def canonical_rational(value) -> str:
    """Validate and normalize an exact rational number to canonical string form.

    Accepts exact `int` (not `bool`), `Fraction`, or reduced/unreduced rational string
    without whitespace or floating-point syntax. Returns `"0"` for zero, `"p"` for integers,
    or `"p/q"` with `q > 1` and `gcd(|p|, q) == 1`.
    """
    require(not isinstance(value, bool), "invalid_number", "bool is not a rational")
    require(not isinstance(value, float), "float_forbidden", "float is not an exact rational")
    if isinstance(value, Q):
        q = value
    elif isinstance(value, int):
        q = Q(value)
    elif isinstance(value, str):
        require(0 < len(value) <= 64 and value == value.strip(), "invalid_number", "invalid rational string")
        require("." not in value and "e" not in value.lower(), "float_forbidden", "decimal syntax forbidden")
        require(bool(_RATIONAL_RE.fullmatch(value)), "invalid_number", f"malformed rational: {value!r}")
        q = Q(value)
    else:
        raise GymError("invalid_number", f"unsupported rational type: {type(value).__name__}")
    if q == 0:
        return "0"
    if q.denominator == 1:
        return str(q.numerator)
    return f"{q.numerator}/{q.denominator}"


def parse_seed(raw) -> tuple[int, str]:
    """Parse an unsigned 64-bit seed from decimal string (preferred) or non-bool int.

    Returns `(seed_int, canonical_decimal_str)`.
    """
    require(not isinstance(raw, bool) and not isinstance(raw, float), "invalid_seed", "seed must be u64 decimal string or int")
    if isinstance(raw, str):
        require(bool(_U64_DEC_RE.fullmatch(raw)), "invalid_seed", f"malformed u64 decimal seed: {raw!r}")
        val = int(raw, 10)
    elif isinstance(raw, int):
        val = raw
    else:
        raise GymError("invalid_seed", f"unsupported seed type: {type(raw).__name__}")
    require(0 <= val <= U64_MAX, "invalid_seed", "seed out of u64 range")
    return val, str(val)


def derive_index_seed(seed_int: int, index: int, salt: str = "") -> int:
    """Deterministically derive an independent seed for `(seed, candidate_index)` so
    batched sampling `(start, count)` is 100% invariant to batch chunking.
    """
    require(0 <= index <= U64_MAX, "invalid_index")
    payload = f"gym/1|{salt}|{seed_int}|{index}".encode("utf-8")
    return int.from_bytes(hashlib.sha256(payload).digest()[:8], "big")


def _pkg_version(name: str):
    if importlib.util.find_spec(name) is None:
        return None
    dist_map = {"z3": "z3-solver", "sage": "sagemath"}
    for cand in (name, dist_map.get(name, "")):
        if not cand:
            continue
        try:
            return importlib.metadata.version(cand)
        except Exception:
            pass
    try:
        mod = __import__(name)
        ver = getattr(mod, "__version__", None)
        if ver is not None:
            return str(ver)
    except Exception:
        pass
    return "installed"


def detect_runtime_manifest(core_sha256: str, verifier_sha256: str, schema_sha256: str) -> dict:
    """Build a truthful `RuntimeManifest` describing the live Python/Sage backend.

    Never claims `sagemath` when running on SymPy fallback or pure Python.
    """
    has_sage = importlib.util.find_spec("sage") is not None
    sage_version = None
    if has_sage:
        try:
            import sage.version as sv
            sage_version = str(getattr(sv, "version", "unknown"))
        except Exception:
            sage_version = "installed"

    has_sympy = importlib.util.find_spec("sympy") is not None
    has_numpy = importlib.util.find_spec("numpy") is not None
    has_scipy = importlib.util.find_spec("scipy") is not None
    has_cvxopt = importlib.util.find_spec("cvxopt") is not None
    has_z3 = importlib.util.find_spec("z3") is not None
    has_egglog = importlib.util.find_spec("egglog") is not None

    if has_sage:
        backend_kind = "sagemath"
        backend_version = f"SageMath {sage_version}"
    elif has_sympy:
        backend_kind = "sympy_fallback"
        backend_version = f"SymPy {_pkg_version('sympy')}"
    else:
        backend_kind = "pure_python"
        backend_version = f"Python {platform.python_version()}"

    deps = {}
    for mod in ("sympy", "numpy", "scipy", "cvxopt", "z3", "egglog"):
        v = _pkg_version(mod)
        if v is not None:
            deps[mod] = v
    if has_sage and sage_version is not None:
        deps["sagemath"] = sage_version

    return {
        "schema": "gym-runtime/1",
        "protocol": PROTOCOL_VERSION,
        "core_version": CORE_VERSION,
        "core_sha256": core_sha256,
        "verifier_sha256": verifier_sha256,
        "schema_sha256": schema_sha256,
        "backend_kind": backend_kind,
        "backend_version": backend_version,
        "python_version": platform.python_version(),
        "os_arch": f"{sys.platform}/{platform.machine()}",
        "dependencies": deps,
        "capabilities": {
            "sagemath": has_sage,
            "sympy": has_sympy,
            "numpy": has_numpy,
            "scipy": has_scipy,
            "cvxopt": has_cvxopt,
            "z3": has_z3,
            "egglog": has_egglog,
            "sage_cross_check": has_sage,
        },
        "rng_algorithm": "sha256_indexed_mt19937",
        "policy_version": POLICY_VERSION,
        "repro_levels": ["byte_replay", "math_reverify", "model_reproduce"],
    }


def make_verification_result(
    *,
    status: str,
    domain_task: str,
    conclusion: dict | None = None,
    scope: str | None = None,
    certificate: dict | None = None,
    reason_code: str | None = None,
    details: dict | None = None,
) -> dict:
    """Construct a `VerificationResult` strictly separating verification status from conclusion."""
    require(status in ("verified", "unknown", "unsupported", "invalid_input"), "invalid_status")
    if status == "verified":
        require(conclusion is not None and scope is not None and certificate is not None,
                "incomplete_verified_result")
    else:
        require(reason_code is not None, "missing_reason_code")
    out = {
        "schema": "gym-verification/1",
        "status": status,
        "domain_task": domain_task,
        "conclusion": conclusion,
        "scope": scope,
        "certificate": certificate,
        "reason_code": reason_code,
    }
    if details is not None:
        out["details"] = details
    return out
