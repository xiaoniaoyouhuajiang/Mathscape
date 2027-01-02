"""Discover a representation as local affine constraints via invertible row operations."""
from collections import deque
from fractions import Fraction as Q

from ..domains.observation import Problem, dot, rational, vector, wire
from ..domains.verifier import verify
from .linear import add, basis, combination, perturb


def apply_rows(A, op):
    """An elementary operation has an explicit inverse obtained by negating q."""
    if not isinstance(op, list) or len(op) != 3:
        raise ValueError("invalid row operation")
    i, j, scale = op
    if (type(i) is not int or type(j) is not int or i == j
            or not (0 <= i < len(A) and 0 <= j < len(A))):
        raise ValueError("expected distinct in-range row indices")
    q = rational(scale)
    if not q:
        raise ValueError("empty row operation")
    rows = list(A)
    rows[i] = add(A[i], q, A[j])
    return tuple(rows)


def columns(row):
    return [i for i, v in enumerate(row) if v]


def local(A):
    return all(len(columns(row)) <= 2 for row in A)


def candidates(A, depth, limit):
    """BFS. Try cancelling a shared coordinate of a dense row. Bound actual trials."""
    if not limit:
        return
    yield A, []
    seen = {A}
    todo = deque([(A, [])])
    count = 1
    while todo and count < limit:
        rows, ops = todo.popleft()
        if len(ops) == depth or local(rows):
            continue
        for i, row in enumerate(rows):
            if len(columns(row)) <= 2:
                continue
            for j, pivot in enumerate(rows):
                if i == j:
                    continue
                for q in sorted({-a/b for a, b in zip(row, pivot) if a and b}):
                    op = [i, j, str(q)]
                    child = apply_rows(rows, op)
                    if child in seen:
                        continue
                    seen.add(child)
                    chain = ops + [op]
                    yield child, chain
                    count += 1
                    if count >= limit:
                        return
                    todo.append((child, chain))


def transport(p, ops):
    if not isinstance(ops, list):
        raise ValueError("expected row operation list")
    m = len(p.y)
    U = tuple(basis(m, j) for j in range(m))
    for op in ops:
        U = apply_rows(U, op)
    # Compute the destination from U rather than trusting a supplied matrix.
    B = tuple(tuple(dot(row, col) for col in zip(*p.A)) for row in U)
    if not local(B):
        raise ValueError("not representable by unary and binary affine constraints")
    return Problem(B, [dot(row, p.y) for row in U], p.c), U


def describe(target, U):
    """A read-only T candidate. Include unary pins and constant consistency checks."""
    constraints = []
    for k, row in enumerate(target.A):
        vertices = columns(row)
        constraints.append({"vertices": vertices, "coefficients": wire(row[j] for j in vertices),
                            "rhs": str(target.y[k]), "row": k})
    return {"from": "rational_linear_system", "to": "affine_constraint_graph",
            "domain": "Q", "scope": "exact_linear_equalities",
            "forward": "B=UA, d=Uy", "U": [wire(r) for r in U],
            "constraints": constraints, "target": wire(target.c),
            "rebuild": "x=x, h=h, w=transpose(U)*mu",
            "lost_information": [], "status": "instance_checked"}


def rebuild(source, target, U, cert):
    verify(target, cert)
    result = dict(cert)
    if cert["kind"] == "recoverable":
        mu = vector(cert["weights"], len(U))
        result["weights"] = wire(dot(mu, col) for col in zip(*U))
    # Coordinates are unchanged, hence x and x' travel without conversion.
    verify(source, result)
    return result


def propagate(p):
    """Each component uses a parameter t and forms x_i = slope_i*t + w_i*y.

    A unary constraint or a closing edge can fix t. Leaves no assumptions on
    connectivity, edge orientation, or signs. Requires consistent readings.
    """
    m, n = len(p.y), len(p.c)
    edges = [columns(row) for row in p.A]
    adj = [[] for _ in range(n)]
    for k, edge in enumerate(edges):
        if len(edge) > 2:
            raise ValueError("dense row in local route")
        for i in edge:
            adj[i].append(k)
    zero = (Q(0),) * m
    forms, log = {}, []
    x = [Q(0)] * n
    total = zero
    changes = []
    for root in range(n):
        if root in forms:
            continue
        queue = deque([root])
        forms[root] = (Q(1), zero)
        log.append({"rule": "parameter", "vertex": root})
        vertices, visited = [], set()
        fixed = None
        while queue:
            i = queue.popleft()
            vertices.append(i)
            s, w = forms[i]
            for k in adj[i]:
                if k in visited:
                    continue
                visited.add(k)
                row = p.A[k]
                # Move the known endpoint to the right of this equation.
                rhs = add(basis(m, k), -row[i], w)
                coef = row[i] * s
                if len(edges[k]) == 2:
                    u, v = edges[k]
                    j = v if i == u else u
                    if j not in forms:
                        a = -coef / row[j]
                        b = tuple(value / row[j] for value in rhs)
                        forms[j] = a, b
                        log.append({"rule": "propagate", "row": k, "from": i,
                                    "to": j, "slope": str(a), "weights": wire(b)})
                        queue.append(j)
                        continue
                    sj, wj = forms[j]
                    rhs = add(rhs, -row[j], wj)
                    coef += row[j] * sj
                if coef and fixed is None:
                    fixed = tuple(value / coef for value in rhs)
                    log.append({"rule": "fix_parameter", "row": k, "vertex": root,
                                "weights": wire(fixed)})

        h = [Q(0)] * n
        for v in vertices:
            s, w = forms[v]
            if fixed is None:
                h[v] = s
            else:
                w = add(w, s, fixed)
            x[v] = dot(w, p.y)
            total = add(total, p.c[v], w)
        if dot(p.c, h):
            changes.append(h)

    if p.observe(x) != p.y:
        raise ValueError("inconsistent readings in local route")
    if changes:
        h = min(changes, key=lambda v: len(columns(v)))
        return perturb(p, x, h), log
    return combination(p, x, total), log
