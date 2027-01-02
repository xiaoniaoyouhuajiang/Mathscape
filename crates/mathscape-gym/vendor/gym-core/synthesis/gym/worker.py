"""Single-line UTF-8 JSON-RPC 2.0 Resident Worker for `mathscape-gym-core` (`gym/1`).

Run under either standard Python or local SageMath built-in Python:
    python3 -m synthesis.gym.worker
    sage -python -m synthesis.gym.worker

Protocol invariants:
- Redirects `sys.stdout` during serving so library prints never corrupt JSON-RPC framing.
- Single-line UTF-8 JSON frames separated by `\n` (the `\n` is NOT part of frame bytes).
- Strict single in-flight request/response semantics: rejects batch arrays, missing/non-string
  request IDs, duplicate keys, NaN/Infinity, and unknown top-level envelope keys.
- Enforces `max_frame_bytes` on BOTH incoming and outgoing frames; oversized responses return
  error `-32001` (`response_frame_too_large`) and NEVER truncate certificates.
"""
import io
import json
import sys

from .contracts import (
    DEFAULT_MAX_FRAME_BYTES,
    GymError,
    MIN_MAX_FRAME_BYTES,
    PROTOCOL_MAJOR,
    PROTOCOL_VERSION,
    detect_runtime_manifest,
    reject_floats,
    require,
    strict_loads,
)
from .distribution import compute_live_digests
from .domains import DOMAIN_ENTRIES
from .generators import GENERATOR_SPECS, list_generators, sample_candidates
from .verifiers import (
    REVIEW_VERSION,
    build_review,
    judge_submission,
    solve_public,
    verify_witness,
)

# Standard JSON-RPC 2.0 error codes + gym/1 application error codes
ERR_PARSE = -32700
ERR_INVALID_REQUEST = -32600
ERR_METHOD_NOT_FOUND = -32601
ERR_INVALID_PARAMS = -32602
ERR_INTERNAL = -32603
ERR_FRAME_LIMIT = -32001
ERR_CAPABILITY = -32002


def _make_error(req_id, code: int, message: str, *, reason_code: str, data: dict | None = None) -> dict:
    err_data = {"reason_code": reason_code}
    if data:
        err_data.update(data)
    return {
        "jsonrpc": "2.0",
        "id": req_id,
        "error": {
            "code": code,
            "message": message,
            "data": err_data,
        },
    }


def _make_result(req_id: str, result: dict) -> dict:
    return {
        "jsonrpc": "2.0",
        "id": req_id,
        "result": result,
    }


class WorkerSession:
    """Stateful single-connection `gym/1` JSON-RPC session."""

    def __init__(self, *, max_frame_bytes: int = DEFAULT_MAX_FRAME_BYTES):
        self.max_frame_bytes = max_frame_bytes
        self.hello_done = False
        self._runtime_cache: dict | None = None

    def _runtime_manifest(self) -> dict:
        if self._runtime_cache is None:
            core_sha, ver_sha, schema_sha, _ = compute_live_digests()
            self._runtime_cache = detect_runtime_manifest(core_sha, ver_sha, schema_sha)
        return self._runtime_cache

    def _handle_hello(self, params: dict) -> dict:
        allowed = {"protocol", "max_frame_bytes", "required_capabilities"}
        require(set(params) <= allowed, "invalid_params", "unknown hello params")

        proto = params.get("protocol", PROTOCOL_VERSION)
        require(isinstance(proto, str) and proto.startswith("gym/"),
                "unsupported_protocol_major", f"unsupported protocol: {proto!r}")
        try:
            major = int(proto.split("/", 1)[1])
        except ValueError as exc:
            raise GymError("unsupported_protocol_major", f"malformed protocol: {proto!r}") from exc
        require(major == PROTOCOL_MAJOR, "unsupported_protocol_major",
                f"expected gym/{PROTOCOL_MAJOR}, got {proto!r}")

        if "max_frame_bytes" in params:
            mfb = params["max_frame_bytes"]
            require(type(mfb) is int and MIN_MAX_FRAME_BYTES <= mfb <= DEFAULT_MAX_FRAME_BYTES,
                    "invalid_max_frame_bytes",
                    f"max_frame_bytes must be int in {MIN_MAX_FRAME_BYTES}..{DEFAULT_MAX_FRAME_BYTES}")
            self.max_frame_bytes = mfb

        runtime = self._runtime_manifest()

        req_caps = params.get("required_capabilities", [])
        require(isinstance(req_caps, list) and all(isinstance(c, str) for c in req_caps),
                "invalid_params", "required_capabilities must be list of strings")
        caps_map = runtime["capabilities"]
        missing = [c for c in req_caps if not caps_map.get(c, False)]
        if missing:
            raise GymError("missing_required_capability",
                           f"missing required capabilities: {', '.join(missing)}")

        domains = [
            entry.descriptor([spec["generator_ref"] for spec in list_generators(entry.task)])
            for entry in DOMAIN_ENTRIES
        ]
        generators = [spec for spec, _ in GENERATOR_SPECS]
        self.hello_done = True

        return {
            "schema": "gym-hello/1",
            "protocol": PROTOCOL_VERSION,
            "protocol_major": PROTOCOL_MAJOR,
            "max_frame_bytes": self.max_frame_bytes,
            "runtime": runtime,
            "domains": domains,
            "generators": generators,
            "limits": {
                "default_max_frame_bytes": DEFAULT_MAX_FRAME_BYTES,
                "min_max_frame_bytes": MIN_MAX_FRAME_BYTES,
                "max_sample_count": 64,
                "max_group_items": 8,
                "max_actions_default": 10_000,
            },
        }

    def _handle_sample(self, params: dict) -> dict:
        allowed = {"generator_ref", "params", "seed", "start", "count", "limits"}
        require(set(params) <= allowed, "invalid_params", "unknown sample params")
        require("generator_ref" in params and "seed" in params, "invalid_params",
                "generator_ref and seed are required")
        return sample_candidates(
            generator_ref=params["generator_ref"],
            params=params.get("params"),
            seed=params["seed"],
            start=params.get("start", 0),
            count=params.get("count", 4),
            limits=params.get("limits"),
        )

    def _handle_solve(self, params: dict) -> dict:
        allowed = {"public", "limits"}
        require(set(params) <= allowed, "invalid_params", "unknown solve params")
        require("public" in params, "invalid_params", "public is required")
        return solve_public(params["public"], limits=params.get("limits"))

    def _handle_verify(self, params: dict) -> dict:
        allowed = {"public", "witness", "claim", "scope"}
        require(set(params) <= allowed, "invalid_params", "unknown verify params")
        require("public" in params and "witness" in params, "invalid_params",
                "public and witness are required")
        return verify_witness(
            params["public"],
            params["witness"],
            claim=params.get("claim"),
            scope=params.get("scope"),
        )

    def _handle_review(self, params: dict) -> dict:
        allowed = {"items", "verified_records", "contrast_spec", "review_version"}
        require(set(params) <= allowed, "invalid_params", "unknown review params")
        require("items" in params and "verified_records" in params, "invalid_params",
                "items and verified_records are required")
        return build_review(
            params["items"],
            params["verified_records"],
            contrast_spec=params.get("contrast_spec"),
            review_version=params.get("review_version", REVIEW_VERSION),
        )

    def _handle_judge(self, params: dict) -> dict:
        allowed = {"public", "prediction", "witness", "scope", "limits"}
        require(set(params) <= allowed, "invalid_params", "unknown judge params")
        require("public" in params, "invalid_params", "public is required")
        return judge_submission(
            params["public"],
            prediction=params.get("prediction"),
            witness=params.get("witness"),
            scope=params.get("scope"),
            limits=params.get("limits"),
        )

    def handle_frame_bytes(self, frame_bytes: bytes) -> bytes:
        """Process a single raw UTF-8 JSON-RPC frame (excluding trailing `\n`) and return response frame bytes."""
        if len(frame_bytes) > self.max_frame_bytes:
            resp = _make_error(
                None,
                ERR_FRAME_LIMIT,
                f"incoming frame exceeds limit ({len(frame_bytes)} > {self.max_frame_bytes})",
                reason_code="request_frame_too_large",
                data={"max_frame_bytes": self.max_frame_bytes, "actual_bytes": len(frame_bytes)},
            )
            return self._encode_response(resp, None)

        try:
            text = frame_bytes.decode("utf-8")
        except UnicodeDecodeError:
            resp = _make_error(None, ERR_PARSE, "invalid UTF-8 frame", reason_code="invalid_utf8")
            return self._encode_response(resp, None)

        try:
            req = strict_loads(text)
        except GymError as exc:
            resp = _make_error(None, ERR_PARSE, exc.message, reason_code=exc.code)
            return self._encode_response(resp, None)

        if not isinstance(req, dict):
            reason = "batch_unsupported" if isinstance(req, list) else "invalid_request"
            resp = _make_error(None, ERR_INVALID_REQUEST, "request must be a JSON object", reason_code=reason)
            return self._encode_response(resp, None)

        if not set(req) <= {"jsonrpc", "id", "method", "params"}:
            resp = _make_error(None, ERR_INVALID_REQUEST, "unexpected top-level keys",
                               reason_code="unexpected_envelope_keys")
            return self._encode_response(resp, None)

        if req.get("jsonrpc") != "2.0":
            resp = _make_error(None, ERR_INVALID_REQUEST, "jsonrpc must be '2.0'",
                               reason_code="invalid_jsonrpc_version")
            return self._encode_response(resp, None)

        req_id = req.get("id")
        if not isinstance(req_id, str) or not (1 <= len(req_id) <= 128):
            resp = _make_error(None, ERR_INVALID_REQUEST, "id must be a non-empty string (1..128 chars)",
                               reason_code="invalid_request_id")
            return self._encode_response(resp, None)

        method = req.get("method")
        if not isinstance(method, str) or not method:
            resp = _make_error(req_id, ERR_INVALID_REQUEST, "method must be a non-empty string",
                               reason_code="invalid_method")
            return self._encode_response(resp, req_id)

        params = req.get("params", {})
        if not isinstance(params, dict):
            resp = _make_error(req_id, ERR_INVALID_PARAMS, "params must be an object",
                               reason_code="invalid_params")
            return self._encode_response(resp, req_id)

        dispatch = {
            "gym.hello": self._handle_hello,
            "gym.sample": self._handle_sample,
            "gym.solve": self._handle_solve,
            "gym.verify": self._handle_verify,
            "gym.review": self._handle_review,
            "gym.judge": self._handle_judge,
        }
        handler = dispatch.get(method)
        if handler is None:
            resp = _make_error(req_id, ERR_METHOD_NOT_FOUND, f"unknown method: {method}",
                               reason_code="method_not_found")
            return self._encode_response(resp, req_id)

        try:
            reject_floats(params, "params")
            result = handler(params)
            resp = _make_result(req_id, result)
        except GymError as exc:
            code = ERR_CAPABILITY if exc.code == "missing_required_capability" else ERR_INVALID_PARAMS
            resp = _make_error(req_id, code, exc.message, reason_code=exc.code)
        except Exception as exc:
            sys.stderr.write(f"[gym.worker] internal error on {method}: {type(exc).__name__}\n")
            sys.stderr.flush()
            resp = _make_error(req_id, ERR_INTERNAL, "internal worker error", reason_code="internal_error")

        return self._encode_response(resp, req_id)

    def _encode_response(self, resp: dict, req_id) -> bytes:
        raw = json.dumps(resp, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        if len(raw) > self.max_frame_bytes:
            # NEVER truncate a certificate or structured result! Emit a strict frame-limit error instead.
            fallback = _make_error(
                req_id,
                ERR_FRAME_LIMIT,
                f"response exceeds max_frame_bytes ({len(raw)} > {self.max_frame_bytes})",
                reason_code="response_frame_too_large",
                data={"max_frame_bytes": self.max_frame_bytes, "actual_bytes": len(raw)},
            )
            return json.dumps(fallback, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        return raw


def serve_stdio() -> int:
    """Run the resident worker over binary stdin/stdout with isolated `sys.stdout`."""
    in_stream = sys.stdin.buffer
    out_stream = sys.stdout.buffer
    # Redirect sys.stdout so stray prints from optional math backends never corrupt protocol lines.
    sys.stdout = io.StringIO()

    session = WorkerSession()
    while True:
        # Read at most max_frame_bytes + 64 KiB + 2 bytes per line to bound memory while
        # still cleanly draining and diagnosing oversized frames.
        hard_cap = session.max_frame_bytes + 65536
        raw_line = in_stream.readline(hard_cap + 2)
        if not raw_line:
            break

        oversized_stream = False
        if not raw_line.endswith(b"\n"):
            # Could be EOF without newline OR a line longer than hard_cap!
            if len(raw_line) > hard_cap:
                oversized_stream = True
                # Drain until newline or EOF so subsequent frames stay aligned.
                while True:
                    chunk = in_stream.readline(65536)
                    if not chunk or chunk.endswith(b"\n"):
                        break

        frame = raw_line.rstrip(b"\r\n")
        if not frame and not oversized_stream:
            continue

        if oversized_stream:
            resp_bytes = session._encode_response(
                _make_error(
                    None,
                    ERR_FRAME_LIMIT,
                    "incoming line exceeded hard frame limit",
                    reason_code="request_frame_too_large",
                    data={"max_frame_bytes": session.max_frame_bytes},
                ),
                None,
            )
        else:
            resp_bytes = session.handle_frame_bytes(frame)

        out_stream.write(resp_bytes + b"\n")
        out_stream.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(serve_stdio())
