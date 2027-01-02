"""Self-contained Mathscape `gym` offline core (protocol `gym/1`).

Separates Domain semantics, Generator candidate production, Verifier / Gate A
certification, and the JSON-RPC 2.0 resident worker without touching historical
`synthesis/lab/` source hashes or frozen packet replay.
"""
from .contracts import (
    CORE_VERSION,
    DEFAULT_MAX_FRAME_BYTES,
    MIN_MAX_FRAME_BYTES,
    POLICY_VERSION,
    PROTOCOL_MAJOR,
    PROTOCOL_VERSION,
    canonical_json_bytes,
    canonical_rational,
    parse_seed,
    sha256_bytes,
    strict_loads,
)

__all__ = [
    "CORE_VERSION",
    "DEFAULT_MAX_FRAME_BYTES",
    "MIN_MAX_FRAME_BYTES",
    "POLICY_VERSION",
    "PROTOCOL_MAJOR",
    "PROTOCOL_VERSION",
    "canonical_json_bytes",
    "canonical_rational",
    "parse_seed",
    "sha256_bytes",
    "strict_loads",
]
