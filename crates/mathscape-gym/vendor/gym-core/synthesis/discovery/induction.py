"""Small, deterministic hypothesis search. No bipartiteness or cycle oracle."""
from collections import Counter
from itertools import combinations, chain
from fractions import Fraction as Q

from ..domains.observation import Problem
from ..domains.solver import solve
from ..domains.verifier import verify
from .linear import basis


def connected_graphs(n):
    edges = tuple(combinations(range(n), 2))
    for size in range(n-1, len(edges)+1):
        for group in combinations(edges, size):
            seen = {0}
            for _ in range(n-1):
                for i, j in group:
                    if i in seen or j in seen:
                        seen.update((i, j))
            if len(seen) == n:
                yield n, group


def unseen():
    """Different sizes. Include long cycles, trees, dense graphs and chords."""
    for n in range(6, 10):
        path = tuple((i, i+1) for i in range(n-1))
        yield n, path
        yield n, tuple(combinations(range(n), 2))
        for j in range(2, n):
            yield n, (*path, (0, j))


def label(n, edges):
    # Can we determine ALL coordinates from noiseless pair sums?
    A = tuple(tuple(Q(k in edge) for k in range(n)) for edge in edges)
    for i in range(n):
        p = Problem(A, [0]*len(A), basis(n, i))
        cert = solve(p)
        verify(p, cert)
        if cert["kind"] == "ambiguous":
            return False
    return True


def features(n, edges):
    adj = [[] for _ in range(n)]
    for i, j in edges:
        adj[i].append(j)
        adj[j].append(i)
    # Boolean matrix powers. Diagonal entries witness closed walks, not simple cycles.
    reach = [{i} for i in range(n)]
    lengths = set()
    for k in range(1, n + 1):
        reach = [{j for v in neighbors for j in adj[v]} for neighbors in reach]
        if any(i in neighbors for i, neighbors in enumerate(reach)):
            lengths.add(k)
    result = {"edges>=vertices": len(edges) >= n,
              "minimum_degree>=2": min(map(len, adj)) >= 2}
    for k in range(2, 5):
        result[f"closed_walk_length={k}"] = k in lengths
    for modulus in range(1, 4):
        for residue in range(modulus):
            key = f"exists_closed_walk_length<=n_mod_{modulus}={residue}"
            result[key] = any(k % modulus == residue for k in lengths)
    return result


def score(graphs):
    errors = Counter()
    first = {}
    size = 0
    for n, edges in graphs:
        size += 1
        unique = label(n, edges)
        for key, prediction in features(n, edges).items():
            errors[key] += int(unique != prediction)
            if unique != prediction and key not in first:
                first[key] = {"n": n, "edges": list(map(list, edges)),
                              "unique": unique, "predicted": prediction}
    return {"size": size, "errors": dict(errors), "first": first}


def induce():
    small = score(chain(connected_graphs(3), connected_graphs(4)))
    initial = [k for k, e in small["errors"].items() if e == 0]
    challenge = score(connected_graphs(5))
    survivors = [k for k in initial if challenge["errors"][k] == 0]
    # Freeze before looking at any held-out labels.
    test = score(unseen())
    return {"scope": "connected simple graphs, exact rational pair sums, full recovery",
            "grade": "empirical_conjecture", "initial": initial, "survivors": survivors,
            "small": small, "challenge": challenge, "test_size": test["size"],
            "test_errors": {k: test["errors"][k] for k in survivors}}
