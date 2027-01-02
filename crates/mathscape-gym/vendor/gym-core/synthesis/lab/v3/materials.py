"""Curated 2F/3F matrix orbit twin pairs and checked auxiliary trajectories."""
from fractions import Fraction as Q
from random import Random

from ...domains.observation import dot, wire
from ..core import blind, check, need, prove
from ..quality import SEED
from . import matrix as mat


def parameters(seed):
    if seed == SEED:
        return 1, 9, 4
    rng = Random(seed)
    return rng.choice((1, 2)), rng.choice((8, 9, 10)), rng.choice((3, 4, 5))


def auxiliary(q, record):
    p = mat.parse(q)
    n = len(p.M)
    if p.goal == "basis":
        start = (Q(0), Q(1), Q(0))[:n]
        path = mat.trace(p.M, start, 4)
        return {
            "probe_start": wire(start),
            "trajectory_4": mat.rows(path),
            "rational_roots": wire(sorted(set(mat.roots(p.M)))),
        }
    if p.goal == "energy":
        start = (Q(0),) * (n - 1) + (Q(1),)
        path = mat.trace(p.M, start, p.limit)
        squares = [str(dot(v, v)) for v in path]
        out = {
            "probe_start": wire(start),
            "trajectory": mat.rows(path),
            "euclidean_squares": squares,
        }
        if record["proof"]["source"]["kind"] == "transient":
            metric_q = dict(task=mat.TASK, field="Q", M=q["M"], goal="metric")
            exact_rescue = blind(metric_q)
            check(metric_q, exact_rescue)
            b = p.M[0][1]
            w = 4 * b * b
            diag_rescue = prove(metric_q, {"op": "metric", "P": [["1", "0"], ["0", str(w)]]})
            out["rescue_metric"] = exact_rescue
            out["diagonal_rescue"] = diag_rescue
        return out
    start = (Q(0),) * (n - 1) + (Q(1),)
    path = mat.trace(p.M, start, 6)
    P = mat.mat(record["action"]["P"], n)
    return {
        "probe_start": wire(start),
        "trajectory_6": mat.rows(path),
        "euclidean_squares": [str(dot(v, v)) for v in path],
        "scored_values": [str(dot(v, mat.mv(P, v))) for v in path],
    }


def quality_pair(kind, items):
    first, second = [mat.parse(item["public"]) for item in items]
    diffs = [(i, j) for i in range(len(first.M)) for j in range(len(first.M))
             if first.M[i][j] != second.M[i][j]]
    need(len(diffs) == 1 and first.goal == second.goal, "twin_change")
    need(mat.charpoly(first.M) == mat.charpoly(second.M), "charpoly_drift")
    kinds = [item["proof"]["source"]["kind"] for item in items]
    if kind == "jordan":
        need(kinds == ["diagonal", "jordan"], "no_jordan_flip")
    elif kind == "transient":
        need(kinds == ["contractive", "transient"], "no_transient_flip")
    else:
        P1 = mat.mat(items[0]["action"]["P"], 3)
        P2 = mat.mat(items[1]["action"]["P"], 3)
        need(P1[0][2] == 0 and P2[0][2] != 0, "no_cascade_coupling")
    return {
        "changed_entry": list(diffs[0]),
        "dimension": len(first.M),
        "goal": first.goal,
        "kinds": kinds,
        "same_charpoly": wire(mat.charpoly(first.M)),
    }


def groups(seed=SEED):
    c_j, burst, cascade = parameters(seed)
    specs = [
        ("jordan", "jordan", [
            dict(task=mat.TASK, field="Q", M=[[2, d, 1], [0, 2, -1], [0, 0, 1]], goal="basis")
            for d in (0, c_j)
        ]),
        ("stability", "transient", [
            dict(task=mat.TASK, field="Q", M=[["3/4", d], [0, "1/2"]],
                 goal="energy", tau=100, limit=8)
            for d in (0, burst)
        ]),
        ("stability", "cascade_metric", [
            dict(task=mat.TASK, field="Q",
                 M=[["1/2", d, 0], [0, "1/2", cascade], [0, 0, "1/2"]], goal="metric")
            for d in (0, cascade)
        ]),
    ]
    index = 1
    for split, kind, questions in specs:
        items = []
        for q in questions:
            pub = mat.parse(q).public()
            record = blind(pub)
            check(pub, record)
            items.append({
                "id": f"M{index:02d}",
                "public": pub,
                **record,
                "extra": auxiliary(pub, record),
            })
            index += 1
        yield split, kind, items, quality_pair(kind, items)
