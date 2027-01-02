"""Blind benchmark v2 (18 cases across 3 deeper 2F/3F domains) with equivalence-class
deduplication and deterministic search node accounting.

Does NOT modify blind v1 (synthesis/blind/requests.json or lab/v2/exchange.py).
"""
from collections import Counter
from fractions import Fraction as Q
from itertools import combinations, product
from random import Random

from ...discovery.linear import basis
from ...discovery.transport import apply_rows, candidates, columns, local
from ...domains.observation import Problem, dot, wire
from ...experiment import digest, encode
from .. import observation
from ..core import Reject, fields, inspect, need, number, strict_json
from ..proposer import RESPONSE_LIMIT, judge
from ..v2 import exchange as ex_v1, temporal
from . import matrix as mat
from .packet import dump

K = 3
BUDGET = 64
DOMAINS = {d.TASK: d for d in (observation, temporal, mat)}
FORMAT = ex_v1.FORMAT | {
    "invalid_shape", "invalid_dimension", "invalid_threshold", "invalid_step", "wrong_goal",
}


def _chained_observation(seed, n, depth, pairs):
    """Construct a public n x n observation matrix with a strict depth-step row chain.
    Pure arithmetic from frozen seed; calls no solver or oracle.
    """
    rng = Random(seed)
    perm_v = rng.sample(range(n), n)
    perm_r = rng.sample(range(n), n)
    B = []
    for u, v in pairs:
        cu = rng.choice((-2, -1, 1, 2))
        cv = rng.choice((-2, -1, 1, 2))
        row = [0] * n
        row[perm_v[u]] = cu
        row[perm_v[v]] = cv
        B.append(tuple(row))
    scales = [rng.choice((-2, -1, 1, 2)) for _ in range(depth)]
    A_raw = list(B)
    for t in range(1, depth + 1):
        A_raw[t] = tuple(a + scales[t - 1] * b for a, b in zip(B[t], B[t - 1]))
    A = [A_raw[i] for i in perm_r]
    x = rng.sample(range(-5, 9), n)
    y = [dot(r, x) for r in A]
    c = basis(n, perm_v[0])
    return Problem(A, y, c).public()


def _time_case(A, P, rounds, c, x0):
    A_q = tuple(tuple(Q(v) for v in r) for r in A)
    P_q = tuple(tuple(Q(v) for v in r) for r in P)
    c_q = tuple(Q(v) for v in c)
    x_q = tuple(Q(v) for v in x0)
    sys_p = temporal.System(A_q, P_q, ((),) * rounds, c_q)
    return temporal.System(A_q, P_q, temporal.observe(sys_p, x_q), c_q).public()


def corpus():
    """18 public problems: 6 linear_observation (6x6/7x7, 3-4 chained steps),
    6 time_observation (5x5/6x6, non-trivial graphs & non-+-1 invariant subspaces),
    6 matrix_orbit (3x3 dense Jordan/diagonal, non-diagonally-stable Lyapunov, 3F energy/gain).
    """
    pairs6 = [(0, 1), (2, 3), (4, 5), (0, 3), (1, 2), (3, 4)]
    pairs7 = [(0, 1), (2, 3), (4, 5), (0, 6), (1, 2), (3, 4), (5, 6)]
    # Pre-audited frozen seeds (3 recoverable + 3 ambiguous, 3 depth-3 6x6 + 3 depth-4 7x7).
    for seed, n, depth, pairs in [
        (10003, 6, 3, pairs6),
        (10504, 6, 3, pairs6),
        (11000, 6, 3, pairs6),
        (11500, 7, 4, pairs7),
        (12039, 7, 4, pairs7),
        (12500, 7, 4, pairs7),
    ]:
        yield _chained_observation(seed, n, depth, pairs)

    # 6 time_observation/v1 cases (5x5 & 6x6):
    # 3 all-time eigen obstructions (dim ker A = 2, non-+-1 eigenvectors, lambda in {2, -2, -1/2})
    yield _time_case(
        [[2, 1, 1, 0, 0], [0, 5, -3, -4, 0], [0, 0, 3, 4, 5]],
        [[0, 1, 1, 0, 8], [0, 0, 1, 0, 1], [0, 0, 0, 1, -7], [0, 0, 0, 0, 2], [1, 0, 0, 0, 0]],
        4, [1, 0, 0, 0, 0], [2, -3, 4, -5, 6],
    )
    yield _time_case(
        [[1, -1, -1, 0, 0, 0], [0, 6, 4, 3, 0, 0], [0, 0, 2, 3, 6, 0], [0, 0, 0, 1, 2, 2]],
        [[0, 1, 1, 0, 0, -3], [0, 0, 1, 0, 0, 1], [0, 0, 0, 1, 0, -6],
         [0, 0, 0, 0, 1, 1], [0, 0, 0, 0, 0, 2], [1, 0, 0, 0, 0, -3]],
        4, [0, 1, 0, 0, 0, 0], [2, -3, 4, -5, 6, -7],
    )
    yield _time_case(
        [[1, 1, 1, 0, 0, 0], [0, 6, 1, 3, 0, 0], [0, 0, 1, 1, 2, 0], [0, 0, 0, 1, 2, -3]],
        [[0, 1, 1, 0, 0, 1], [0, 0, 1, 0, 0, "5/2"], [0, 0, 0, 1, 0, "5/2"],
         [0, 0, 0, 0, 1, "-3/2"], [0, 0, 0, 0, 0, -1], [1, 0, 0, 0, 0, "-5/2"]],
        4, [0, 0, 1, 0, 0, 0], [2, -3, 4, -5, 6, -7],
    )
    # 3 multi-round recoverable weights cases (5x5 & 6x6, all shorter prefixes ambiguous)
    yield _time_case(
        [[1, -1, 0, 0, 0], [0, 1, 1, 0, 0]],
        [[0, 1, 0, 0, 0], [0, 0, 1, 0, 0], [0, 0, 0, 1, 1], [1, 0, 0, 0, -1], [0, 1, 0, 1, 0]],
        3, [0, 0, 0, 0, 1], [2, -1, 3, -2, 4],
    )
    yield _time_case(
        [[1, 1, 0, 0, 0, 0], [0, 0, 1, -1, 0, 0]],
        [[0, 1, 1, 0, 0, 0], [0, 0, 1, 0, 0, 0], [0, 0, 0, 1, 1, 0],
         [0, 0, 0, 0, 1, -1], [1, 0, 0, 0, 0, 1], [-1, 0, 1, 0, 0, 0]],
        3, [0, 0, 0, 0, 0, 1], [3, -2, 1, 4, -1, 2],
    )
    yield _time_case(
        [[1, -1, 0, 0, 0, 0], [0, 0, 1, -1, 0, 0]],
        [[1, 0, 0, 0, 0, 0], [0, 0, 1, 0, 0, 0], [0, 0, 0, 1, 0, 0],
         [0, 0, 0, 0, 1, 0], [0, 0, 0, 0, 0, 1], [1, 0, 0, 1, 0, 1]],
        4, [1, 0, 0, 0, 0, 0], [2, 5, -1, 3, -2, 4],
    )

    # 6 matrix_orbit/v1 cases:
    for q in [
        dict(task=mat.TASK, field="Q",
             M=[[-6, 1, 4], [-5, -2, 5], [-9, 1, 7]], goal="basis"),
        dict(task=mat.TASK, field="Q",
             M=[[-7, 5, 5], [-5, 3, 5], [-5, 5, 3]], goal="basis"),
        dict(task=mat.TASK, field="Q",
             M=[["6/5", 1], ["-1/2", 0]], goal="metric"),
        dict(task=mat.TASK, field="Q",
             M=[["1/2", "3/2", "1/2"], [0, "6/5", 1], [0, "-1/2", 0]], goal="metric"),
        dict(task=mat.TASK, field="Q",
             M=[["2/5", "-1/2", "1/5"], ["1/2", "2/5", "-1/5"], ["-1/5", "1/5", "1/2"]],
             goal="energy", tau=20, limit=8),
        dict(task=mat.TASK, field="Q",
             M=[["-7/5", 4, 2], [-2, "13/5", 2], [0, 2, "3/5"]],
             goal="energy", tau=140, limit=8),
    ]:
        yield mat.parse(q).public()


def export():
    items = []
    for i, public in enumerate(sorted(corpus(), key=lambda obj: digest(encode(obj))), 1):
        d = DOMAINS[public["task"]]
        grammar = {
            **d.GRAMMAR,
            "top_k": K,
            "output": "One JSON object with case_id, request_sha256 and candidates "
                      "(1 to 3 ranked action objects). No additional keys or prose.",
        }
        if d is temporal:
            grammar["meaning"] += " k=len(y)-1. w and h are flat arrays."
            grammar["actions"] = list(d.GRAMMAR["actions"])
        if d is observation:
            grammar["actions"] = [{
                "op": "rows",
                "steps": "1..4 [i,j,q] operations, zero-based i!=j, q!=0. "
                         "Row i += q*row j. Finish with <=2 nonzeros per row.",
            }]
        item = {"case_id": f"V{i:02d}", "task": d.TASK, "public": public, "grammar": grammar}
        items.append(dict(item, request_sha256=digest(encode(item))))
    need(len(items) == 18, "case_count")
    return {
        "suite": "blind/v2",
        "instructions": 'Return only {"responses":[...]} as JSON. Include exactly one '
                        'object per case. Copy case_id and request_sha256 exactly. Use only '
                        'the listed actions. Q denotes rationals. No markdown, explanations or code.',
        "requests": items,
    }


def save(path):
    document = export()
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as out:
        out.write(dump(document).encode())
    return {
        "suite": "v2",
        "count": len(document["requests"]),
        "batch_sha256": digest(encode(document["requests"])),
    }


def _ray(vec):
    vals = [number(v) for v in vec]
    scale = next(v for v in vals if v != 0)
    return wire(v / scale for v in vals)


def canonical_key(public, action, record):
    """Map an accepted action to its canonical equivalence class representative."""
    task = public["task"]
    op = action["op"]
    if task == observation.TASK:
        if op == "rows":
            # Commuting step permutations and factorizations share the exact operator U.
            return encode(["rows", record["proof"]["T"]["U"]])
        if op == "perturb":
            return encode(["perturb", _ray(action["vector"])])
        return encode([op, wire(number(v) for v in action["vector"])])
    if task == temporal.TASK:
        if op == "eigen":
            return encode(["eigen", _ray(action["h"]), str(number(action["lambda"]))])
        return encode([op, wire(number(v) for v in action["vector"])])
    # matrix_orbit/v1
    if op == "gain":
        return encode(["gain", _ray(action["x"]), action["k"]])
    if op == "metric":
        n = len(public["M"])
        P = mat.mat(action["P"], n)
        p00 = P[0][0]  # P > 0 guarantees P[0][0] > 0; fold positive scalar multiples.
        norm_P = [[str(v / p00) for v in row] for row in P]
        return encode(["metric", norm_P])
    # op == "basis": normalize each Jordan block up to scalar multiple and sort blocks.
    n = len(public["M"])
    T_cols = mat.tr(mat.mat(action["T"], n))
    J = mat.mat(record["proof"]["source"]["J"], n)
    blocks, start = [], 0
    for i in range(n):
        if i + 1 == n or J[i][i + 1] == 0:
            chain = T_cols[start:i + 1]
            lead = next(v for v in chain[0] if v != 0)
            norm_chain = [wire(v / lead for v in col) for col in chain]
            blocks.append([str(J[start][start]), i - start + 1, norm_chain])
            start = i + 1
    blocks.sort()
    return encode(["basis", blocks])


def adjudicate_detail(request, action):
    allowed = {a["op"] for a in request["grammar"]["actions"]}
    if type(action) is not dict:
        return {"status": "invalid_action", "key": None}
    if type(action.get("op")) is not str or action["op"] not in allowed:
        return {"status": "unknown_action", "key": None}
    res = judge(request["public"], action)
    if res["status"] != "accepted":
        return {"status": res["status"], "key": None}
    return {
        "status": "accepted",
        "key": canonical_key(request["public"], action, res["record"]),
    }


def baseline_search(public):
    """Cheap deterministic bounded search (BUDGET=64 nodes, zero hidden oracles).
    Returns (top_k_actions, expanded_nodes).
    """
    task = public["task"]
    if task == observation.TASK:
        p = observation.parse(public)
        visited = []
        for rows, ops in candidates(p.A, depth=4, limit=BUDGET):
            visited.append((rows, ops))
        ranked = sorted(
            [(rows, ops) for rows, ops in visited if ops],
            key=lambda item: (sum(max(0, len(columns(r)) - 2) for r in item[0]), len(item[1])),
        )
        return [{"op": "rows", "steps": ops} for _, ops in ranked[:K]], len(visited)

    if task == temporal.TASK:
        p = temporal.parse(public)
        n = len(p.c)
        rows = temporal.stack(p).A
        options, nodes = [], 0
        # Bounded 2- and 3-row half-integer linear combination probe.
        for size in (2, 3):
            for idxs in combinations(range(len(rows)), size):
                for signs in product((Q(1, 2), Q(-1, 2), Q(1), Q(-1)), repeat=size):
                    nodes += 1
                    if nodes > BUDGET // 2:
                        break
                    comb = tuple(sum(s * rows[r][j] for s, r in zip(signs, idxs)) for j in range(n))
                    if comb == p.c:
                        w = [Q(0)] * len(rows)
                        for s, r in zip(signs, idxs):
                            w[r] = s
                        options.append({"op": "weights", "vector": wire(w)})
                        if len(options) >= K:
                            return options[:K], nodes
                if nodes > BUDGET // 2:
                    break
        # Bounded ternary vector probe in {-1, 0, 1}^n for ker(A) eigen-directions.
        for vec in product((-1, 0, 1), repeat=n):
            if nodes >= BUDGET:
                break
            if not any(vec) or next(v for v in vec if v) < 0:
                continue
            nodes += 1
            if not any(temporal.mv(p.A, vec)) and dot(p.c, vec) != 0:
                for lam in (-1, 1):
                    options.append({"op": "eigen", "h": list(vec), "lambda": lam})
                if len(options) >= K:
                    return options[:K], nodes
        if not options:
            options.append({"op": "weights", "vector": ["0"] * len(rows)})
        return options[:K], nodes

    # matrix_orbit/v1 cheap bounded baseline (no algebraic root/Lyapunov linear-system solver).
    p = mat.parse(public)
    n = len(p.M)
    options, nodes = [], 0
    if p.goal == "basis":
        # Probe identity and single-entry elementary shear matrices I +- E_ij.
        trials = [mat.eye(n)]
        for i, j in product(range(n), repeat=2):
            if i != j:
                for s in (1, -1):
                    grid = [list(r) for r in mat.eye(n)]
                    grid[i][j] = Q(s)
                    trials.append(tuple(tuple(r) for r in grid))
        for T in trials[:BUDGET]:
            nodes += 1
            options.append({"op": "basis", "T": mat.rows(T)})
        return options[:K], nodes
    if p.goal == "metric":
        # Probe diagonal metrics diag(1, w2, ...).
        for weights in product((1, 2, 4, 8, 16), repeat=n - 1):
            if nodes >= BUDGET:
                break
            nodes += 1
            diag = (Q(1),) + tuple(Q(w) for w in weights)
            P = tuple(tuple(diag[i] if i == j else Q(0) for j in range(n)) for i in range(n))
            options.append({"op": "metric", "P": mat.rows(P)})
        return options[:K], nodes
    # energy or gain: try P=I (if energy) and coordinate basis starts at k=1, 2.
    if p.goal == "energy":
        nodes += 1
        options.append({"op": "metric", "P": mat.rows(mat.eye(n))})
    for k in (1, 2):
        for e in mat.eye(n):
            nodes += 1
            options.append({"op": "gain", "x": wire(e), "k": k})
    return options[:K], nodes


def summarize(rows):
    n = len(rows)
    math_errors, syntax_errors = Counter(), Counter()
    for row in rows:
        for reason in ([row["envelope_error"]] if row["envelope_error"] else row["proposed"]):
            if reason != "accepted":
                (syntax_errors if reason in FORMAT else math_errors)[reason] += 1
    invalid = sum(r["format_error"] for r in rows)
    result = {
        "cases": n,
        "format_error_cases": invalid,
        "format_error_rate": round(invalid / n, 4),
        "format_reasons": dict(syntax_errors),
        "math_rejections": dict(math_errors),
        "baseline_expanded_nodes": sum(r["baseline_expanded_nodes"] for r in rows),
    }
    for key in ("proposed", "baseline", "matched"):
        first = sum(r[key][:1] == ["accepted"] for r in rows)
        solved = sum("accepted" in r[key] for r in rows)
        accepted_total = sum(r[f"{key}_accepted"] for r in rows)
        unique_total = sum(r[f"{key}_unique_accepted"] for r in rows)
        redundant_total = accepted_total - unique_total
        result[key] = {
            "top1": first,
            "top1_rate": round(first / n, 4),
            "top_k": solved,
            "coverage": round(solved / n, 4),
            "slots": sum(len(r[key]) for r in rows),
            "accepted_candidates": accepted_total,
            "unique_accepted": unique_total,
            "redundant_accepted": redundant_total,
            "uniqueness_rate": round(unique_total / accepted_total, 4) if accepted_total else 0.0,
        }
    return result


def benchmark(data=None, origin="deterministic_baseline_v2"):
    need(type(origin) is str and 1 <= len(origin.strip()) <= 100, "invalid_origin")
    requests = export()["requests"]
    if data is None:
        # Baseline-only self-evaluation mode (when --responses is omitted).
        data = {
            "responses": [
                {
                    "case_id": req["case_id"],
                    "request_sha256": req["request_sha256"],
                    "candidates": baseline_search(req["public"])[0],
                }
                for req in requests
            ]
        }
    bound = ex_v1.bind(data, requests)
    rows = []
    for req in requests:
        cid = req["case_id"]
        error = None
        try:
            items = ex_v1.unpack(bound[cid])
        except Reject as exc:
            error, items = str(exc), []
        prop_details = [adjudicate_detail(req, a) for a in items]
        base_actions, base_nodes = baseline_search(req["public"])
        base_details = [adjudicate_detail(req, a) for a in base_actions]
        mix_details = prop_details[:K - 1]
        if not any(d["status"] == "accepted" for d in mix_details):
            mix_details = mix_details + base_details[:K - len(mix_details)]

        def stats(details):
            statuses = [d["status"] for d in details]
            keys = [d["key"] for d in details if d["status"] == "accepted"]
            return statuses, len(keys), len(set(keys))

        p_stat, p_acc, p_uniq = stats(prop_details)
        b_stat, b_acc, b_uniq = stats(base_details)
        m_stat, m_acc, m_uniq = stats(mix_details)
        rows.append({
            "case_id": cid,
            "task": req["task"],
            "request_sha256": req["request_sha256"],
            "envelope_error": error,
            "format_error": bool(error or FORMAT.intersection(p_stat)),
            "baseline_expanded_nodes": base_nodes,
            "proposed": p_stat,
            "proposed_accepted": p_acc,
            "proposed_unique_accepted": p_uniq,
            "proposed_redundant_accepted": p_acc - p_uniq,
            "baseline": b_stat,
            "baseline_accepted": b_acc,
            "baseline_unique_accepted": b_uniq,
            "matched": m_stat,
            "matched_accepted": m_acc,
            "matched_unique_accepted": m_uniq,
        })
    metrics = {task: summarize([r for r in rows if r["task"] == task]) for task in DOMAINS}
    metrics["all"] = summarize(rows)
    return {
        "suite": "blind/v2",
        "origin": origin,
        "batch_sha256": digest(encode(requests)),
        "top_k": K,
        "node_budget_per_case": BUDGET,
        "metrics": metrics,
        "cases": rows,
    }
