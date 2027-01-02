"""Alternative constructive solution for consistent connected pair observations."""
from fractions import Fraction as Q
from .observation import dot, wire
from .pairs import endpoints


def graph_route(p):
    """Write every channel as s_i * t + w_i * y, then inspect closing edges.

    This solver sees only the public instance, never the generating assignment.
    'steps' describe a replayable candidate route, not a proof-assistant trace.
    """
    edges = [endpoints(r) for r in p.A]
    a, b = endpoints(p.c)
    m = len(edges)
    zero = (Q(0),) * m
    unit = [tuple(Q(i == j) for j in range(m)) for i in range(m)]
    forms = {0: (1, zero)}
    steps = [{"rule": "root", "output": "v0", "inputs": [], "sign": 1,
              "weights": wire(zero)}]
    while len(forms) < len(p.c):
        before = len(forms)
        for k, (i, j) in enumerate(edges):
            if (i in forms) == (j in forms):
                continue
            if j in forms:
                i, j = j, i
            s, w = forms[i]
            z = tuple(u - v for u, v in zip(unit[k], w))
            forms[j] = (-s, z)
            steps.append({"rule": "propagate_sum", "inputs": [f"v{i}", f"m{k}"],
                          "output": f"v{j}", "sign": -s, "weights": wire(z)})
        if len(forms) == before:
            raise ValueError("pair graph must be connected")

    root = None
    for k, (i, j) in enumerate(edges):
        s, w = forms[i]
        t, v = forms[j]
        if s + t:
            root = tuple((r - x - y) / (s + t) for r, x, y in zip(unit[k], w, v))
            steps.append({"rule": "fix_root", "inputs": [f"v{i}", f"v{j}", f"m{k}"],
                          "output": "t", "weights": wire(root)})
            break

    def state(t):
        return tuple(forms[i][0] * t + dot(forms[i][1], p.y)
                     for i in range(len(p.c)))

    x = state(dot(root, p.y) if root is not None else Q(0))
    if p.observe(x) != p.y:
        raise ValueError("graph route needs consistent readings")
    s, w = forms[a]
    t, v = forms[b]
    if root is None and s + t:
        other = state(Q(1))
        cert = {"kind": "ambiguous", "x": wire(x), "other": wire(other)}
        steps.append({"rule": "two_assignments",
                      "inputs": [f"m{k}" for k in range(m)] +
                                [f"v{i}" for i in range(len(p.c))],
                      "output": "target", "parameter_values": ["0", "1"]})
    else:
        weights = tuple(r + u + (s + t) * z
                        for r, u, z in zip(w, v, root if root is not None else zero))
        cert = {"kind": "recoverable", "x": wire(x), "weights": wire(weights),
                "value": str(dot(weights, p.y))}
        steps.append({"rule": "combine", "inputs": [f"v{a}", f"v{b}"] +
                      (["t"] if s + t else []), "output": "target",
                      "weights": wire(weights)})
    return cert, steps
