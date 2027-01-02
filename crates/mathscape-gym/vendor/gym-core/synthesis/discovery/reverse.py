"""Work backwards from checked proofs to public exercises and contrast cases."""
import json
from hashlib import sha256
from fractions import Fraction as Q
from itertools import chain, combinations

from ..domains.observation import Problem, dot, vector
from ..domains.solver import solve
from ..domains.verifier import verify
from .forward import goals
from .linear import add, basis, point
from .search import Budget, search, validate_route, witness
from .transport import columns


def blind(public, budget):
    """No proof, graph, seed, row map or hidden state enters the solver."""
    p = Problem.parse(json.loads(json.dumps(public)))
    result = search(p, budget)
    for entry in result["routes"]:
        validate_route(p, entry)
    baseline = solve(p)
    verify(p, baseline)
    if result["status"] not in ("unknown", baseline["kind"]):
        raise ArithmeticError("independent solver disagrees")
    return result


def direct_readout(p):
    """Reject a target which is zero or a scalar multiple of one observation."""
    if not any(p.c):
        return True
    k = columns(p.c)[0]
    return any(r[k] and all(a*p.c[k] == b*r[k] for a, b in zip(r, p.c))
               for r in p.A)


def subset(p, indices):
    return Problem([p.A[i] for i in indices], [p.y[i] for i in indices], p.c)


class NoContrast(ValueError):
    """Skip this proof. No inference about other proofs is implied."""


def repair(p, cert, budget):
    """Hide the distinguishing perturbation. Add a reading c + sum of old rows.

    The added reading changes by exactly c*h on the two witness states.
    Recovering the target still requires cancelling at least one old reading.
    """
    original = blind(p.public(), budget)
    if original["status"] != "ambiguous":
        raise NoContrast("could not rediscover the perturbation within budget")
    x = vector(cert["x"], len(p.c))
    h = vector(witness(p, cert)["vector"], len(p.c))
    for size in (2, 1):
        for indices in combinations(range(len(p.A)), size):
            row = p.c
            for i in indices:
                row = add(row, Q(1), p.A[i])
            if not dot(row, h):
                continue
            fixed = Problem((*p.A, row), (*p.y, dot(row, x)), p.c)
            if direct_readout(fixed):
                continue
            result = blind(fixed.public(), budget)
            if result["status"] == "recoverable":
                return {"change": {"inserted": len(p.y), "cancel": list(indices),
                                   "separation": str(dot(row, h))},
                        "questions": [{"public": p.public(), "result": original},
                                      {"public": fixed.public(), "result": result}]}
    raise NoContrast("no nontrivial extra observation within budget")


def contrast(p, cert, budget=Budget(), *, require_exchange=False):
    """Hide a linear reconstruction. Change a used premise to break uniqueness.

    Prefer exchanging one premise for an unused observation over deleting it.
    Try all such exchanges before weakening the statement. Return only checked
    pairs for which every variable is still observed, even on the negative side.
    """
    verify(p, cert)
    if cert["kind"] == "ambiguous" and not require_exchange:
        return repair(p, cert, budget)
    if cert["kind"] != "recoverable" or direct_readout(p):
        raise NoContrast("need a nontrivial reconstruction proof")
    used = witness(p, cert)["requires"]
    unused = sorted(set(range(len(p.y))) - set(used))
    base = subset(p, used)
    if not all(map(any, zip(*base.A))):
        raise NoContrast("unobserved variable after slicing")
    answer = blind(base.public(), budget)
    if answer["status"] != "recoverable":
        raise NoContrast("cannot reproduce the sliced proof within budget")
    skipped = []
    for extra in chain(unused, [] if require_exchange else [None]):
        for old in sorted(used, key=lambda k: len(columns(p.A[k]))):
            replacement = [extra if i == old else i for i in used]
            alt = subset(p, [i for i in replacement if i is not None])
            coverage = all(map(any, zip(*alt.A)))
            case = {"removed": old, "inserted": extra}
            if not coverage:
                skipped.append(dict(case, reason="unobserved_variable"))
                continue
            changed = blind(alt.public(), budget)
            if changed["status"] != "ambiguous":
                skipped.append(dict(case, reason=changed["status"]))
                continue
            return {"used": used, "unused": unused, "change": case, "skipped": skipped,
                    "questions": [{"public": base.public(), "result": answer},
                                  {"public": alt.public(), "result": changed}]}
    raise NoContrast("no checked contrast within the allowed edits and budget")


def pose(A, y, budget=Budget(support=2, states=36), limit=600):
    """Construct a challenge from a consistent observation model without a goal."""
    if type(limit) is not int or limit < 0:
        raise ValueError("expected nonnegative inference limit")
    x = point(A, y, len(A[0]))
    if x is None:
        raise ValueError("inconsistent source observations")
    skipped = []
    for p, construction in goals(A, y, x, limit):
        try:
            pair = contrast(p, construction["certificate"], budget, require_exchange=True)
        except NoContrast as exc:
            skipped.append({"c": p.public()["c"], "reason": str(exc)})
            continue
        return {"parent": p.public(), "forward": construction, "limit": limit,
                "rejected": skipped, **pair}
    raise NoContrast("no suitable proof within the given inference and search budgets")


def family(seed, n, mixed):
    """Sample equations only. Neither the target nor the answer is specified."""
    if not 5 <= n <= 16:
        raise ValueError("expected 5 to 16 coordinates")
    digest = sha256(f"joint/v1/{seed}/{n}".encode()).digest()
    order = sorted(range(n), key=lambda i: digest[i])
    state = tuple(Q(int(v) - 80, 3 if n % 2 == 0 else 1) for v in digest[n:2*n])
    units = [basis(n, i) for i in order]
    rows = []
    for i in range(n):
        factor = 2 if n % 2 == 0 and i == n-1 else 1
        rows.append(add(units[i], factor, units[(i+1) % n]))
    if mixed:
        rows[0] = add(rows[0], Q(2), rows[1])
    rows.append(add(add(rows[1], Q(-1), rows[2]), Q(1), rows[3]))
    rows.sort(key=lambda row: sha256(f"{seed}/{row}".encode()).digest())
    return pose(tuple(rows), tuple(dot(row, state) for row in rows))
