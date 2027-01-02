"""Public contract for exact, unconstrained rational observations Mx=y, target c*x."""
from dataclasses import dataclass
from fractions import Fraction as Q
import re

Vector = tuple[Q, ...]
TASK = "linear_observation/v1"


def rational(x) -> Q:
    # Avoid silent float approximations, True == 1, and accidental Sage literals.
    if type(x) is int or isinstance(x, Q):
        return Q(x)
    if isinstance(x, str) and re.fullmatch(r"-?[0-9]+(?:/[1-9][0-9]*)?", x):
        return Q(x)
    raise ValueError(f"expected integer or rational n/d, got {x!r}")


def vector(seq, size: int) -> Vector:
    if not isinstance(seq, (list, tuple)) or len(seq) != size:
        raise ValueError(f"expected a vector of length {size}")
    return tuple(map(rational, seq))


def dot(u, v) -> Q:
    return sum((a * b for a, b in zip(u, v, strict=True)), Q(0))


def wire(v):
    return [str(x) for x in v]


@dataclass(frozen=True)
class Problem:
    A: tuple[Vector, ...]
    y: Vector
    c: Vector

    def __post_init__(self):
        if not isinstance(self.A, (list, tuple)) or not self.A:
            raise ValueError("expected at least one measurement")
        if not isinstance(self.c, (list, tuple)) or not self.c:
            raise ValueError("target must specify at least one coordinate")
        object.__setattr__(self, "c", vector(self.c, len(self.c)))
        object.__setattr__(self, "y", vector(self.y, len(self.A)))
        object.__setattr__(self, "A", tuple(vector(r, len(self.c)) for r in self.A))

    def public(self):
        return {"task": TASK, "field": "Q", "A": list(map(wire, self.A)),
                "y": wire(self.y), "c": wire(self.c)}

    @classmethod
    def parse(cls, d):
        if not isinstance(d, dict) or set(d) != {"task", "field", "A", "y", "c"}:
            raise ValueError("expected only task, field, A, y, c")
        if d["task"] != TASK or d["field"] != "Q":
            raise ValueError("unsupported task or field")
        return cls(d["A"], d["y"], d["c"])

    def observe(self, x):
        return tuple(dot(r, x) for r in self.A)
