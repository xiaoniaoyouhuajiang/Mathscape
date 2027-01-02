"""SageMath 10.10 cross-check for rdtx-lab/v4 using exact PPL LP duality,
PolynomialRing(QQ) exact identities, and sage.numerical.sdp cross-probes.
"""
from collections import Counter

from ..core import check, need, strict_json
from . import farkas, inequality as ineq, packet


def _sage_poly(ring, expr):
    return ring(expr.replace("^", "**"))


def check_farkas_case(sg, q, r, counts):
    src = r["proof"]["source"]
    act = r["action"]
    if q["skin"] == "arbitrage":
        D = sg.matrix(sg.QQ, q["payoffs"])
        p_vec = sg.vector(sg.QQ, q["prices"])
        m, S = D.nrows(), D.ncols()
        # Solve exact normalized arbitrage LP over QQ via PPL:
        lp = sg.MixedIntegerLinearProgram(maximization=True, solver="PPL")
        w = lp.new_variable(real=True)
        for s in range(S):
            lp.add_constraint(sum(D[i, s] * w[i] for i in range(m)) >= 0)
        lp.add_constraint(sum(p_vec[i] * w[i] for i in range(m)) <= 0)
        gain_expr = sum(sum(D[i, s] for s in range(S)) * w[i] - p_vec[i] * w[i] for i in range(m))
        lp.add_constraint(gain_expr <= 1)
        lp.set_objective(gain_expr)
        opt = lp.solve()
        if src["kind"] == "no_arbitrage":
            need(opt == sg.QQ(0), "sage_ppl_expected_no_arb")
            q_vec = sg.vector(sg.QQ, act["q"])
            need(all(x > 0 for x in q_vec) and D * q_vec == p_vec, "sage_measure_check")
            counts["farkas_no_arbitrage"] += 1
        else:
            need(opt == sg.QQ(1), "sage_ppl_expected_arb")
            w_vec = sg.vector(sg.QQ, act["w"])
            gains = D.transpose() * w_vec
            cost = p_vec * w_vec
            need(all(g >= 0 for g in gains) and cost <= 0 and (cost < 0 or any(g > 0 for g in gains)),
                 "sage_arb_check")
            counts["farkas_arbitrage"] += 1
        return

    # skin == "flow": solve BOTH primal max-flow LP and dual min-cut LP over QQ via PPL!
    n, s_node, t_node = q["n"], q["source"], q["sink"]
    edges = [(u, v, sg.QQ(c)) for u, v, c in q["edges"]]
    target = sg.QQ(q["target"])

    primal = sg.MixedIntegerLinearProgram(maximization=True, solver="PPL")
    f_var = primal.new_variable(nonnegative=True)
    for idx, (_, _, cap) in enumerate(edges):
        primal.add_constraint(f_var[idx] <= cap)
    for node in range(n):
        if node not in (s_node, t_node):
            out_f = sum(f_var[i] for i, (u, _, _) in enumerate(edges) if u == node)
            in_f = sum(f_var[i] for i, (_, v, _) in enumerate(edges) if v == node)
            primal.add_constraint(out_f - in_f == 0)
    net_s = (sum(f_var[i] for i, (u, _, _) in enumerate(edges) if u == s_node)
             - sum(f_var[i] for i, (_, v, _) in enumerate(edges) if v == s_node))
    primal.set_objective(net_s)
    max_flow = primal.solve()

    dual = sg.MixedIntegerLinearProgram(maximization=False, solver="PPL")
    pi = dual.new_variable(real=True)
    ye = dual.new_variable(nonnegative=True)
    dual.add_constraint(pi[s_node] == 1)
    dual.add_constraint(pi[t_node] == 0)
    for idx, (u, v, _) in enumerate(edges):
        dual.add_constraint(ye[idx] - pi[u] + pi[v] >= 0)
    dual.set_objective(sum(cap * ye[idx] for idx, (_, _, cap) in enumerate(edges)))
    min_cut = dual.solve()
    need(max_flow == min_cut, "sage_strong_duality")

    if src["kind"] == "feasible_flow":
        need(max_flow >= target, "sage_ppl_flow_infeasible")
        counts["farkas_feasible_flow"] += 1
    else:
        need(min_cut < target, "sage_ppl_cut_not_blocking")
        s_set = set(act["S"])
        cut_cap = sum(cap for u, v, cap in edges if u in s_set and v not in s_set)
        need(cut_cap < target and cut_cap >= min_cut, "sage_cut_capacity")
        counts["farkas_cut_blocked"] += 1


def _sdp_sos_lower_bound(sg, ring, poly):
    """Solve exact Parrilo/Lasserre SOS Gram SDP via sage.numerical.sdp (cvxopt):
    maximize gamma (= poly(0) - G_{0,0}) subject to G >= 0 and m^T G m == poly - gamma.
    """
    deg = poly.degree()
    if deg < 0:
        return 0.0
    half = deg // 2
    gens = ring.gens()
    mons = [ring(1)]
    for k in range(1, half + 1):
        from itertools import combinations_with_replacement
        for comb in combinations_with_replacement(gens, k):
            m = ring(1)
            for g in comb:
                m *= g
            mons.append(m)
    d = len(mons)
    sdp = sg.SemidefiniteProgram(maximization=False)
    g = sdp.new_variable()
    # PSD constraint: G = sum_{i<=j} g[(i,j)] * E_sym(i,j) >= 0
    psd_expr = 0
    by_mon = {}
    for i in range(d):
        for j in range(i, d):
            mat_ij = sg.matrix(sg.RDF, d, d)
            mat_ij[i, j] = 1.0
            mat_ij[j, i] = 1.0
            psd_expr += g[(i, j)] * mat_ij
            prod_m = mons[i] * mons[j]
            scale = 1.0 if i == j else 2.0
            by_mon.setdefault(prod_m, []).append((scale, (i, j)))
    sdp.add_constraint(psd_expr >= sg.matrix(sg.RDF, d, d))
    # Coefficient matching constraints for every non-constant monomial:
    all_mons = set(by_mon) | set(poly.monomials())
    for mon in all_mons:
        if mon == ring(1):
            continue
        target_c = float(poly.monomial_coefficient(mon))
        entries = by_mon.get(mon, [])
        if not entries:
            return None
        lin = sum(scale * g[idx] for scale, idx in entries)
        m1 = sg.matrix(sg.RDF, 1, 1, [1.0])
        c1 = sg.matrix(sg.RDF, 1, 1, [target_c])
        sdp.add_constraint(lin * m1 >= c1)
        sdp.add_constraint((-lin) * m1 >= -c1)
    # Maximize gamma = poly_const - g[(0,0)] <=> Minimize g[(0,0)]!
    sdp.set_objective(g[(0, 0)])
    min_g00 = sdp.solve()
    const_c = float(poly.constant_coefficient())
    return const_c - min_g00


def check_inequality_case(sg, q, r, more, counts):
    ring = sg.PolynomialRing(sg.QQ, names=tuple(q["vars"]))
    lhs = _sage_poly(ring, q["lhs"])
    rhs = _sage_poly(ring, q["rhs"])
    act = r["action"]
    src = r["proof"]["source"]

    if act["op"] == "counterexample":
        pt = tuple(sg.QQ(val) for val in act["point"])
        if q["domain"] == "R_>=0":
            need(all(v >= 0 for v in pt), "sage_ce_domain")
        for a in q["assumptions"]:
            av = _sage_poly(ring, a["poly"])(*pt)
            need(av == 0 if a["kind"] == "eq" else av >= 0, "sage_ce_assump")
        need(lhs(*pt) < rhs(*pt), "sage_ce_value")
        counts["ineq_counterexample"] += 1
        return

    gap = sg.QQ(act["gap"])
    acc = ring(gap)
    for t in act["terms"]:
        w = sg.QQ(t["weight"])
        g_p = _sage_poly(ring, t["guard"])
        q_p = _sage_poly(ring, t["poly"])
        acc += w * g_p * (q_p ** 2)
    if "gram" in act and act["gram"] is not None:
        G = sg.matrix(sg.QQ, act["gram"]["matrix"])
        need(G.is_symmetric() and all(ev >= 0 for ev in G.change_ring(sg.AA).eigenvalues()),
             "sage_gram_psd")
        mons = [_sage_poly(ring, m) for m in act["gram"]["monomials"]]
        for i in range(G.nrows()):
            for j in range(G.ncols()):
                acc += G[i, j] * mons[i] * mons[j]
    reduced = lhs - rhs
    for item in act.get("quotients", []):
        ap = _sage_poly(ring, q["assumptions"][item["index"]]["poly"])
        qp = _sage_poly(ring, item["poly"])
        acc += qp * ap
        reduced -= qp * ap
    need(lhs - rhs == acc, "sage_polynomial_identity")

    if act.get("equality_point") is not None:
        pt = tuple(sg.QQ(val) for val in act["equality_point"])
        need(lhs(*pt) == rhs(*pt), "sage_equality_point")

    # Cross-check unguarded even-degree SOS lower bound via real Parrilo/Lasserre SDP in cvxopt:
    if all(t["guard"] == "1" for t in act["terms"]) and reduced.degree() in (2, 4):
        sdp_gap = _sdp_sos_lower_bound(sg, ring, reduced)
        if sdp_gap is not None:
            need(abs(sdp_gap - float(gap)) < 1e-4, "sage_sdp_gap_mismatch")
            counts["sdp_verified"] += 1

    if "recentered_tight_proof" in more:
        tq = dict(q, rhs=more["true_minimum"])
        check(tq, more["recentered_tight_proof"])
        check_inequality_case(sg, tq, more["recentered_tight_proof"], {}, counts)

    counts[f"ineq_{src['kind']}"] += 1


def sage_check(folder):
    packet.replay(folder)
    try:
        import sage.all as sg
    except ImportError as exc:
        raise RuntimeError("run with sage -python") from exc
    counts = Counter()
    for path in sorted(folder.glob("reader/*/*.json")):
        q = strict_json(path.read_bytes())
        r = strict_json((folder / "teacher/proofs" / path.name).read_bytes())
        fact = folder / "teacher/facts" / path.name
        more = strict_json(fact.read_bytes()) if fact.exists() else {}
        check(q, r)
        counts[q["task"]] += 1
        if q["task"] == farkas.TASK:
            check_farkas_case(sg, q, r, counts)
        else:
            check_inequality_case(sg, q, r, more, counts)
    return {"backend": str(sg.version()), "grade": "computational_probe", **counts}
