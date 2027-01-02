"""Solve only the public problem. Retain the left transformation while eliminating."""
from fractions import Fraction as Q

from .observation import Problem, dot, wire


def solve(p: Problem) -> dict:
    m, n = len(p.y), len(p.c)
    # [A | y | I] -> [R | b | L], with R=LA and b=Ly.
    rows = [list(r) + [p.y[i]] + [Q(j == i) for j in range(m)]
            for i, r in enumerate(p.A)]
    pivots = []
    for j in range(n):
        k = len(pivots)
        i = next((i for i in range(k, m) if rows[i][j]), None)
        if i is None:
            continue
        rows[k], rows[i] = rows[i], rows[k]
        rows[k] = [x / rows[k][j] for x in rows[k]]
        for a, row in enumerate(rows):
            if a != k and row[j]:
                rows[a] = [x - row[j] * b for x, b in zip(row, rows[k])]
        pivots.append(j)

    for row in rows[len(pivots):]:
        if row[n]:
            return {"kind": "inconsistent", "weights": wire(row[n + 1:])}

    x = [Q(0)] * n
    for j, row in zip(pivots, rows):
        x[j] = row[n]

    # Probe a basis of ker(A), one free variable at a time.
    for j in range(n):
        if j in pivots:
            continue
        h = [Q(0)] * n
        h[j] = Q(1)
        for k, row in zip(pivots, rows):
            h[k] = -row[j]
        if dot(p.c, h):
            return {"kind": "ambiguous", "x": wire(x),
                    "other": wire(a + b for a, b in zip(x, h))}

    coeffs = [p.c[j] for j in pivots]
    weights = [dot(coeffs, (r[n + 1 + j] for r in rows[:len(pivots)]))
               for j in range(m)]
    return {"kind": "recoverable", "x": wire(x), "weights": wire(weights),
            "value": str(dot(weights, p.y))}
