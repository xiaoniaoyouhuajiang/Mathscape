"""Blind benchmark v3 (12 Direction B cases: 6 duality_farkas/v1 + 6 inequality_tightness/v1)
with canonical equivalence-class deduplication and deterministic search node accounting.

Keeps blind/requests.json (v1) and blind/v2/requests.json (v2) 100% untouched.
"""
from collections import Counter
from fractions import Fraction as Q
from itertools import combinations, product

from ...domains.observation import dot, wire
from ...experiment import digest, encode
from ..core import Reject, need, number
from ..proposer import judge
from ..v2 import exchange as ex_v1
from . import farkas, inequality as ineq
from .packet import dump

K = 3
BUDGET = 64
DOMAINS = {d.TASK: d for d in (farkas, ineq)}
FORMAT = ex_v1.FORMAT | {
    "invalid_dimensions", "invalid_terminals", "invalid_edges", "duplicate_edge",
    "negative_capacity", "invalid_target", "wrong_skin_action", "invalid_cut",
    "invalid_vars", "invalid_assumptions", "invalid_polynomial", "unknown_variable",
    "invalid_terms", "invalid_gram", "invalid_quotients", "invalid_point",
    "invalid_relaxations",
}


def corpus():
    """12 public Direction B problems (zero overlap with examples/rdtx-lab-v4):
    - 6 duality_farkas/v1 (3 Quant 5-6 state option books + 3 directed 6-7 node flow networks)
    - 6 inequality_tightness/v1 (2 tight + 2 strict_gap + 2 counterexample across 2-4 variables)
    """
    # --- 3 Quant multi-state pricing books (5-6 states, 4 contracts) ---
    # Q1 (5 states, 4 contracts -> no_arbitrage, non-uniform q > 0 required)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "arbitrage",
        "payoffs": [
            ["1", "1", "1", "1", "1"],
            ["4", "3", "2", "1", "0"],
            ["2", "1", "0", "0", "0"],
            ["0", "0", "0", "1", "3"],
        ],
        "prices": ["1", "2", "11/20", "13/20"],
    }).public()

    # Q2 (5 states, 4 contracts -> arbitrage requiring 4-leg butterfly/box portfolio)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "arbitrage",
        "payoffs": [
            ["1", "1", "1", "1", "1"],
            ["4", "3", "2", "1", "0"],
            ["3", "2", "1", "0", "0"],
            ["0", "0", "1", "2", "3"],
        ],
        "prices": ["1", "2", "6/5", "7/10"],
    }).public()

    # Q3 (6 states, 4 contracts -> arbitrage on boundary mispricing across 6 states)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "arbitrage",
        "payoffs": [
            ["1", "1", "1", "1", "1", "1"],
            ["5", "4", "3", "2", "1", "0"],
            ["3", "2", "1", "0", "0", "0"],
            ["0", "0", "0", "1", "2", "4"],
        ],
        "prices": ["1", "5/2", "1", "2/5"],
    }).public()

    # --- 3 Directed 6-7 node flow networks ---
    # F1 (6 nodes, 10 edges -> feasible_flow requiring residual rerouting to reach target 9)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "flow",
        "n": 6, "source": 0, "sink": 5, "target": "9",
        "edges": [
            [0, 1, "5"], [0, 2, "5"],
            [1, 2, "2"], [1, 3, "3"], [2, 4, "4"],
            [3, 2, "2"], [4, 3, "3"],
            [3, 5, "5"], [4, 5, "4"], [1, 4, "2"],
        ],
    }).public()

    # F2 (6 nodes, 10 edges -> cut_blocked: source out=11, sink in=11, hidden 3-node min-cut=8 < 9)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "flow",
        "n": 6, "source": 0, "sink": 5, "target": "9",
        "edges": [
            [0, 1, "6"], [0, 2, "5"],
            [1, 2, "3"], [1, 3, "2"], [2, 3, "2"],
            [2, 4, "4"], [4, 1, "3"],
            [3, 5, "6"], [4, 5, "2"], [3, 4, "3"],
        ],
    }).public()

    # F3 (7 nodes, 12 edges -> cut_blocked: source out=12, sink in=12, 4-node min-cut=9 < 10)
    yield farkas.parse({
        "task": farkas.TASK, "field": "Q", "skin": "flow",
        "n": 7, "source": 0, "sink": 6, "target": "10",
        "edges": [
            [0, 1, "6"], [0, 2, "6"],
            [1, 3, "5"], [2, 4, "5"], [1, 2, "3"],
            [3, 2, "2"], [3, 5, "3"], [4, 5, "2"],
            [3, 6, "2"], [4, 6, "2"], [5, 6, "8"], [4, 3, "2"],
        ],
    }).public()

    # --- 6 Inequality tightness problems (2 tight + 2 strict_gap + 2 counterexample) ---
    for q in [
        # I1: asymmetric weighted Cauchy-Schwarz (tight at (1, 2, 3), NOT symmetric!)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b", "c"], "domain": "R_>=0",
            "assumptions": [{"kind": "eq", "poly": "a + 2*b + 3*c - 14"}],
            "lhs": "a^2 + b^2 + c^2", "rhs": "14", "goal": "tightness",
        },
        # I2: non-symmetric cyclic cubic on R_>=0 (tight at (1, 1, 1) with weights 2/3, 1/3)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b", "c"], "domain": "R_>=0",
            "assumptions": [],
            "lhs": "a^3 + b^3 + c^3", "rhs": "a^2*b + b^2*c + c^2*a", "goal": "tightness",
        },
        # I3: 3-variable conflicting equality loci -> strict_gap (gap = 5/8)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b", "c"], "domain": "R_>=0",
            "assumptions": [{"kind": "eq", "poly": "a + b + c - 3"}],
            "lhs": "a^2 + b^2 + c^2 + (a - 2)^2 + (b - 1)^2", "rhs": "3", "goal": "tightness",
        },
        # I4: unconstrained coupled quadratic over R -> strict_gap (gap = 1)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b"], "domain": "R",
            "assumptions": [],
            "lhs": "2*a^2 - 2*a*b + b^2 - 2*a + 3", "rhs": "1", "goal": "tightness",
        },
        # I5: 3-var symmetric + corner passing trap -> counterexample on 2-var edge (3/2, 3/2, 0)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b", "c"], "domain": "R_>=0",
            "assumptions": [{"kind": "eq", "poly": "a + b + c - 3"}],
            "lhs": "a^2 + b^2 + c^2 + 3*a*b*c", "rhs": "6", "goal": "tightness",
        },
        # I6: 4-var symmetric + corner + adjacent-pair passing trap -> counterexample at (2, 0, 2, 0)
        {
            "task": ineq.TASK, "field": "Q", "vars": ["a", "b", "c", "d"], "domain": "R_>=0",
            "assumptions": [{"kind": "eq", "poly": "a + b + c + d - 4"}],
            "lhs": "a^2 + b^2 + c^2 + d^2 + 2*a*b + 2*b*c + 2*c*d + 2*d*a",
            "rhs": "12", "goal": "tightness",
        },
    ]:
        yield ineq.parse(q).public()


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
        item = {"case_id": f"B{i:02d}", "task": d.TASK, "public": public, "grammar": grammar}
        items.append(dict(item, request_sha256=digest(encode(item))))
    need(len(items) == 12, "case_count")
    return {
        "suite": "blind/v3",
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
        "suite": "v3",
        "count": len(document["requests"]),
        "batch_sha256": digest(encode(document["requests"])),
    }


def _positive_ray(vec):
    """Fold positive scalar multiples v ~ alpha * v (alpha > 0), preserving signs!"""
    vals = [number(v) for v in vec]
    scale = abs(next(v for v in vals if v != 0))
    return wire(v / scale for v in vals)


def canonical_key(public, action, record):
    """Map an accepted B1/B2 candidate to its canonical mathematical equivalence class."""
    task = public["task"]
    op = action["op"]
    if task == farkas.TASK:
        if op == "measure":
            return encode(["measure", wire(number(v) for v in action["q"])])
        if op == "arbitrage":
            return encode(["arbitrage", _positive_ray(action["w"])])
        if op == "flow":
            return encode(["flow", wire(number(v) for v in action["f"])])
        return encode(["cut", sorted(action["S"])])

    # inequality_tightness/v1
    p = ineq.parse(public)
    if op == "counterexample":
        pts = [number(v) for v in action["point"]]
        probes = record["proof"]["probes"]["homogeneity"]
        if not p.assumptions and probes["homogeneous"] and any(pts):
            scale = abs(next(v for v in pts if v != 0))
            return encode(["counterexample_ray", wire(v / scale for v in pts)])
        return encode(["counterexample", wire(pts)])

    # op == "sos": fold term permutations, sign flips p vs -p, scalar shifts w*(c*p)^2 == (w*c^2)*p^2,
    # and additive splits of identical guarded squares!
    merged = {}
    for item in action["terms"]:
        w = number(item["weight"])
        g_poly = ineq.parse_poly(item["guard"], p.vars)
        q_poly = ineq.parse_poly(item["poly"], p.vars)
        if not q_poly:
            continue
        lead_exp = max(q_poly)
        lead_coef = q_poly[lead_exp]
        monic = {k: v / lead_coef for k, v in q_poly.items()}
        eff_w = w * (lead_coef ** 2)
        key = (
            tuple(sorted((k, str(v)) for k, v in g_poly.items())),
            tuple(sorted((k, str(v)) for k, v in monic.items())),
        )
        merged[key] = merged.get(key, Q(0)) + eff_w
    norm_terms = sorted(
        [[[[list(e), c] for e, c in k[0]], [[list(e), c] for e, c in k[1]]], str(w)]
        for k, w in merged.items() if w != 0
    )
    eq_pt = wire(number(v) for v in action["equality_point"]) if action.get("equality_point") else None
    return encode(["sos", str(number(action["gap"])), norm_terms, eq_pt])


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
    """Cheap bounded deterministic search (BUDGET=64 nodes, no Simplex/Edmonds-Karp/SOS oracle)."""
    task = public["task"]
    options, nodes = [], 0
    if task == farkas.TASK:
        p = farkas.parse(public)
        if p.skin == "arbitrage":
            m, S = len(p.prices), len(p.payoffs[0])
            # 1. Probe uniform and linear-ramp state weights:
            for q_cand in (
                [Q(1, S)] * S,
                [Q(s + 1, S * (S + 1) // 2) for s in range(S)],
            ):
                nodes += 1
                if tuple(dot(row, q_cand) for row in p.payoffs) == p.prices:
                    options.append({"op": "measure", "q": wire(q_cand)})
            if not options:
                options.append({"op": "measure", "q": [str(Q(1, S))] * S})
            # 2. Bounded ternary portfolio scan in {-1, 0, 1}^m (up to BUDGET nodes):
            for w in product((-1, 0, 1), repeat=m):
                if nodes >= BUDGET:
                    break
                if not any(w) or sum(map(bool, w)) > 2:
                    continue
                nodes += 1
                gains = [dot(col, w) for col in zip(*p.payoffs)]
                if min(gains) >= 0 and dot(p.prices, w) <= 0 and (dot(p.prices, w) < 0 or max(gains) > 0):
                    options.append({"op": "arbitrage", "w": wire(w)})
                    if len(options) >= K:
                        return options[:K], nodes
            for i in range(m):
                if len(options) >= K or nodes >= BUDGET:
                    break
                nodes += 1
                options.append({"op": "arbitrage", "w": wire(int(k == i) for k in range(m))})
            return options[:K], nodes

        # skin == "flow": enumerate 1-node and 2-node cuts containing source (no residual BFS),
        # plus greedy single-edge / 2-hop forward path trials up to BUDGET.
        others = [v for v in range(p.n) if v not in (p.source, p.sink)]
        cut_pool = [[p.source]] + [[p.source, u] for u in others] + [[p.source] + others]
        for s_cand in cut_pool:
            if nodes >= BUDGET:
                break
            nodes += 1
            s_set = set(s_cand)
            cap_sum = sum((cap for u, v, cap in p.edges if u in s_set and v not in s_set), Q(0))
            if cap_sum < p.target:
                options.append({"op": "cut", "S": sorted(s_cand)})
                if len(options) >= K:
                    return options[:K], nodes
        if not options:
            options.append({"op": "cut", "S": [p.source]})
        # Probe single simple s->u->t or s->u->v->t path allocations without multi-path superposition:
        for mid in others:
            if nodes >= BUDGET or len(options) >= K:
                break
            nodes += 1
            e1 = next((i for i, (u, v, _) in enumerate(p.edges) if (u, v) == (p.source, mid)), None)
            e2 = next((i for i, (u, v, _) in enumerate(p.edges) if (u, v) == (mid, p.sink)), None)
            f_vec = [Q(0)] * len(p.edges)
            if e1 is not None and e2 is not None:
                amt = min(p.edges[e1][2], p.edges[e2][2])
                f_vec[e1] = f_vec[e2] = amt
            options.append({"op": "flow", "f": wire(f_vec)})
        while len(options) < K:
            options.append({"op": "flow", "f": ["0"] * len(p.edges)})
        return options[:K], nodes

    # inequality_tightness/v1 cheap baseline (up to BUDGET probe nodes):
    # Checks symmetric point, single-axis corners, and unweighted pairwise squares (no Elimination/LDL^T).
    p = ineq.parse(public)
    n = len(p.vars)
    probes = ineq.compute_probes(p)
    # Only test symmetric center and single-coordinate corners (not 2-var edge/opposite-pair faces):
    corners = [b for b in probes["boundary_axes"] if sum(Q(v) != 0 for v in b["point"]) <= 1]
    for sample in (probes["symmetric_ray"][:1] + corners):
        if nodes >= BUDGET:
            break
        nodes += 1
        if Q(sample["slack"]) < 0:
            options.append({"op": "counterexample", "point": sample["point"]})
    # Try small unweighted combinations of (x_i - x_j)^2 and x_i^2 with gap in (0, 1):
    eq_guess = probes["symmetric_ray"][0]["point"] if probes["symmetric_ray"] else ["1"] * n
    base_polys = [f"{p.vars[i]} - {p.vars[j]}" for i, j in combinations(range(n), 2)] + list(p.vars)
    for r_size in (1, min(2, len(base_polys))):
        for sub in combinations(base_polys, r_size):
            for gap_try in ("0", "1"):
                if nodes >= BUDGET:
                    break
                nodes += 1
                cand = {
                    "op": "sos",
                    "gap": gap_try,
                    "terms": [{"weight": "1", "guard": "1", "poly": expr} for expr in sub],
                }
                if gap_try == "0":
                    cand["equality_point"] = eq_guess
                if judge(public, cand)["status"] == "accepted":
                    options.append(cand)
                    if len(options) >= K:
                        return options[:K], nodes
    options.append({
        "op": "sos",
        "gap": "0",
        "terms": [{"weight": "1", "guard": "1", "poly": base_polys[0]}],
        "equality_point": eq_guess,
    })
    for sample in (corners + probes["symmetric_ray"][:1]):
        if len(options) >= K:
            break
        options.append({"op": "counterexample", "point": sample["point"]})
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


def benchmark(data=None, origin="deterministic_baseline_v3"):
    need(type(origin) is str and 1 <= len(origin.strip()) <= 100, "invalid_origin")
    requests = export()["requests"]
    if data is None:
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
        "suite": "blind/v3",
        "origin": origin,
        "batch_sha256": digest(encode(requests)),
        "top_k": K,
        "node_budget_per_case": BUDGET,
        "metrics": metrics,
        "cases": rows,
    }
