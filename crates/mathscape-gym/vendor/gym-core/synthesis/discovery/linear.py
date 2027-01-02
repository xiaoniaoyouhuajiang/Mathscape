"""Synthesize local witnesses without knowing which kind of proof will succeed."""
from fractions import Fraction as Q
from itertools import combinations

from ..domains.observation import dot, wire


def point(A, y, n):
    """Find one feasible point. Set free coordinates to zero, or return None."""
    rows = [list(row) + [rhs] for row, rhs in zip(A, y, strict=True)]
    pivots = []
    for j in range(n):
        k = len(pivots)
        i = next((i for i in range(k, len(rows)) if rows[i][j]), None)
        if i is None:
            continue
        rows[i], rows[k] = rows[k], rows[i]
        rows[k] = [v / rows[k][j] for v in rows[k]]
        for i in range(k + 1, len(rows)):
            scale = rows[i][j]
            if scale:
                rows[i] = [a - scale * b for a, b in zip(rows[i], rows[k])]
        pivots.append(j)
    if any(row[n] for row in rows[len(pivots):]):
        return None
    x = [Q(0)] * n
    for i in reversed(range(len(pivots))):
        j = pivots[i]
        x[j] = rows[i][n] - dot(rows[i][j+1:n], x[j+1:])
    return tuple(x)


def basis(n, j):
    return tuple(Q(i == j) for i in range(n))


def add(u, scale, v):
    return tuple(a + scale * b for a, b in zip(u, v, strict=True))


def combination(p, x, weights):
    return {"kind": "recoverable", "x": wire(x), "weights": wire(weights),
            "value": str(dot(p.y, weights))}


def perturb(p, x, h):
    return {"kind": "ambiguous", "x": wire(x), "other": wire(add(x, Q(1), h))}


def proposals(p, x, support):
    """Enumerate supports, not coefficients. Solve each small constraint exactly."""
    m, n = len(p.y), len(p.c)
    systems = [
        ("weights", m, tuple(zip(*p.A)), p.c, combination),
        # Any visible change can be rescaled to c*h = 1 over Q.
        ("perturbation", n, (*p.A, p.c), (Q(0),) * m + (Q(1),), perturb),
    ]
    for size in range(min(support, max(m, n)) + 1):
        for name, width, A, rhs, make in systems:
            for indices in combinations(range(width), size):
                sub = [[row[i] for i in indices] for row in A]
                result = point(sub, rhs, size)
                cert = None
                if result is not None:
                    v = [Q(0)] * width
                    for j, q in zip(indices, result):
                        v[j] = q
                    cert = make(p, x, v)
                yield name, indices, cert
