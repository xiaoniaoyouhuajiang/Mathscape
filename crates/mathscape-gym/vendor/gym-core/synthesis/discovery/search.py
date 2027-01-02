"""Compare supported constructions and explicit maps, with independent checks."""
from dataclasses import asdict, dataclass
from fractions import Fraction as Q
from itertools import islice

from ..domains.observation import Problem, vector, wire
from ..domains.verifier import verify
from .linear import point, proposals
from .transport import candidates, columns, describe, local, propagate, rebuild, transport


@dataclass(frozen=True)
class Budget:
    support: int = 3
    trials: int = 128
    depth: int = 2
    states: int = 32

    def __post_init__(self):
        if any(type(k) is not int or k < 0 for k in asdict(self).values()):
            raise ValueError("budgets must be nonnegative integers")


def witness(p: Problem, cert):
    """Local X at the source. Keep the entire feasibility obligation separate."""
    if cert["kind"] == "ambiguous":
        x = vector(cert["x"], len(p.c))
        z = vector(cert["other"], len(p.c))
        h = tuple(b - a for a, b in zip(x, z))
        return {"type": "perturbation", "vector": wire(h), "support": columns(h),
                "requires": list(range(len(p.y))), "checks": ["Ah=0", "c*h!=0"]}
    w = vector(cert["weights"], len(p.y))
    checks = (["w*A=0", "w*y!=0"] if cert["kind"] == "inconsistent"
              else ["w*A=c", "w*y=value"])
    return {"type": "weights", "vector": wire(w), "support": columns(w),
            "requires": columns(w), "checks": checks}


def route(p, name, cert, attempts, **extra):
    verify(p, cert)
    w = witness(p, cert)
    cost = {"source_support": len(w["support"]), "attempts": attempts,
            "row_operations": len(extra.get("operations", [])),
            "propagation_steps": len(extra.get("steps", []))}
    return {"route": name, "certificate": cert, "X": w, "cost": cost, **extra}


def validate_route(p, entry):
    """Check mathematical content without trusting route labels or stored results."""
    if not isinstance(entry, dict):
        raise ValueError("expected a route")
    cert = entry.get("certificate")
    verify(p, cert)
    if entry.get("X") != witness(p, cert):
        raise ValueError("source construction disagrees with certificate")
    if entry.get("route") == "local":
        dest, U = transport(p, entry.get("operations"))
        if entry.get("destination") != dest.public() or entry.get("T") != describe(dest, U):
            raise ValueError("destination does not match transport")
        target_cert, steps = propagate(dest)
        if steps != entry.get("steps") or target_cert != entry.get("target_certificate"):
            raise ValueError("destination proof mismatch")
        if rebuild(p, dest, U, target_cert) != cert:
            raise ValueError("target proof does not reconstruct source")
    elif entry.get("route") not in ("sparse", "contradiction"):
        raise ValueError("unknown route")


def preference(entry):
    cost = entry["cost"]
    return (cost["source_support"], cost["row_operations"] + cost["propagation_steps"],
            cost["attempts"])


def search(p: Problem, budget=Budget()):
    # Establish only consistency. Never pass the target to this step.
    x = point(p.A, p.y, len(p.c))
    result = {"budget": asdict(budget), "trials": [], "transports": [], "routes": []}
    routes = result["routes"]
    if x is None:
        w = point((*zip(*p.A), p.y), (Q(0),) * len(p.c) + (Q(1),), len(p.y))
        if w is None:
            raise ArithmeticError("missing contradiction witness")
        routes.append(route(p, "contradiction", {"kind": "inconsistent", "weights": wire(w)}, 1))
    else:
        for name, indices, cert in islice(proposals(p, x, budget.support), budget.trials):
            result["trials"].append({"type": name, "support": list(indices),
                                     "satisfied": cert is not None})
            if cert is not None:
                routes.append(route(p, "sparse", cert, len(result["trials"])))
                break  # First successful support is smallest within this grammar.

        for rows, ops in candidates(p.A, budget.depth, budget.states):
            result["transports"].append({"operations": ops, "applicable": local(rows)})
            if not local(rows):
                continue
            dest, U = transport(p, ops)
            target, steps = propagate(dest)
            source = rebuild(p, dest, U, target)
            routes.append(route(p, "local", source, len(result["transports"]),
                                operations=ops, destination=dest.public(), T=describe(dest, U),
                                steps=steps, target_certificate=target))
    routes.sort(key=preference)
    if len({r["certificate"]["kind"] for r in routes}) > 1:
        raise ArithmeticError("checked proofs disagree")
    result["status"] = routes[0]["certificate"]["kind"] if routes else "unknown"
    return result
