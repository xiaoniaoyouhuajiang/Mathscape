"""Bounded inference from observations alone. Every derived form carries its proof."""
from collections import deque
from fractions import Fraction as Q
from .linear import add, basis
from .transport import columns
from ..domains.observation import Problem, dot, wire
from ..domains.verifier import verify


def goals(A, y, feasible, limit=600):
    """Emit new one-coordinate queries by cancelling a coordinate with an input.

    The grammar prefers forms of support <= 2. Retain a distinct proof when
    it depends on a different subset of readings. Only package a checked goal.
    """
    initial = [columns(row) for row in A]
    given = {ids[0] for ids in initial if len(ids) == 1}
    queue = deque((r, basis(len(A), k), k, []) for k, r in enumerate(A))
    seen = set()
    trials = 0
    while queue:
        form, weights, start, log = queue.popleft()
        for j in columns(form):
            for k, row in enumerate(A):
                if not row[j] or weights[k]:
                    continue
                if trials >= limit:
                    return
                trials += 1
                scale = -form[j] / row[j]
                reduced = add(form, scale, row)
                active = columns(reduced)
                if not 1 <= len(active) <= 2:
                    continue
                w = add(weights, scale, basis(len(A), k))
                lead = reduced[active[0]]
                c = tuple(v / lead for v in reduced)
                key = c, tuple(columns(w))
                if key in seen:
                    continue
                seen.add(key)
                steps = log + [{"rule": "cancel", "row": k, "coordinate": j,
                                "scale": str(scale), "form": wire(reduced)}]
                if len(active) > 1:
                    queue.append((reduced, w, start, steps))
                elif active[0] not in given:
                    # The seed state is used only for feasibility, never to pick c.
                    p = Problem(A, y, c)
                    cert = {"kind": "recoverable", "weights": wire(q / lead for q in w),
                            "value": str(dot(w, y) / lead), "x": wire(feasible)}
                    verify(p, cert)
                    yield p, {"trials": trials, "start": start, "steps": steps,
                              "normalize_by": str(lead), "certificate": cert}
