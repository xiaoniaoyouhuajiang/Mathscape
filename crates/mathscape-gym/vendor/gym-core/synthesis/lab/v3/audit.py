"""SageMath 10.10 cross-check for matrix_orbit/v1 and rdtx-lab/v3."""
from collections import Counter

from ..core import check, need, strict_json
from . import matrix as mat, packet


def positive_definite(sg, P):
    need(P.is_symmetric(), "sage_not_symmetric")
    n = P.nrows()
    minors = [P.matrix_from_rows_and_columns(range(k), range(k)).det()
              for k in range(1, n + 1)]
    need(all(m > 0 for m in minors), "sage_not_pd")
    # Cross-check against Algebraic Real Field eigenvalues independently of Sylvester minors.
    eigs = P.change_ring(sg.AA).eigenvalues()
    need(all(ev > 0 for ev in eigs), "sage_aa_eigenvalues")
    return minors


def spectral_radius_below_one(sg, M):
    eigs = M.change_ring(sg.QQbar).eigenvalues()
    need(all(abs(ev) < 1 for ev in eigs), "sage_spectral_radius")


def check_matrix_case(sg, q, r, more, counts):
    V = lambda v: sg.vector(sg.QQ, v)
    M_fn = lambda v: sg.matrix(sg.QQ, v)
    M = M_fn(q["M"])
    n = M.nrows()
    src = r["proof"]["source"]
    act = r["action"]
    # Cross-check characteristic polynomial against Sage's exact charpoly.
    cp = [sg.QQ(c) for c in r["proof"]["charpoly"]]
    sage_cp = list(reversed(M.charpoly().list()))
    need(cp == sage_cp, "sage_charpoly_mismatch")

    if act["op"] == "basis":
        T = M_fn(act["T"])
        J = M_fn(src["J"])
        need(T.is_invertible() and T.det() == sg.QQ(src["det"]), "sage_det")
        need(T.inverse() * M * T == J, "sage_similarity")
        # Compare invariant Jordan structure directly against Sage's jordan_form over QQ.
        jf = M.jordan_form(sg.QQ)
        # Canonicalize multiset of (eigenvalue, block_size) from J and Sage's jordan_form.
        def blocks(B):
            out, start = [], 0
            for i in range(B.nrows()):
                if i + 1 == B.nrows() or B[i, i + 1] == 0:
                    out.append((B[start, start], i - start + 1))
                    start = i + 1
            return sorted(out)
        need(blocks(J) == blocks(jf), "sage_jordan_blocks")
        need((all(sz == 1 for _, sz in blocks(J))) == (src["kind"] == "diagonal"), "sage_jordan_kind")
        counts[f"basis_{src['kind']}"] += 1
    elif act["op"] == "metric":
        P = M_fn(act["P"])
        if q["goal"] == "energy":
            need(P == sg.identity_matrix(sg.QQ, n), "sage_not_identity")
        loss = P - M.transpose() * P * M
        need(loss == M_fn(src["loss"]), "sage_loss_matrix")
        p_minors = positive_definite(sg, P)
        l_minors = positive_definite(sg, loss)
        need([str(m) for m in p_minors] == src["minors"], "sage_p_minors")
        need([str(m) for m in l_minors] == src["loss_minors"], "sage_loss_minors")
        spectral_radius_below_one(sg, M)
        counts[f"metric_{src['kind']}"] += 1
    else:
        spectral_radius_below_one(sg, M)
        x0 = V(act["x"])
        k = act["k"]
        need(x0 != 0, "sage_zero_start")
        for step, raw in enumerate(src["path"]):
            need(M**step * x0 == V(raw), "sage_trajectory")
        xk = M**k * x0
        ratio = (xk * xk) / (x0 * x0)
        need(ratio == sg.QQ(src["ratio"]) and ratio > sg.QQ(q["tau"]), "sage_gain_ratio")
        counts["gain_transient"] += 1

    if "trajectory_4" in more:
        x0 = V(more["probe_start"])
        need([M**i * x0 for i in range(5)] == [V(row) for row in more["trajectory_4"]], "sage_aux_traj4")
    if "trajectory" in more:
        x0 = V(more["probe_start"])
        for i, (row, sq) in enumerate(zip(more["trajectory"], more["euclidean_squares"])):
            xi = M**i * x0
            need(xi == V(row) and xi * xi == sg.QQ(sq), "sage_aux_energy")
    if "rescue_metric" in more:
        mq = dict(task=mat.TASK, field="Q", M=q["M"], goal="metric")
        check(mq, more["rescue_metric"])
        check_matrix_case(sg, mq, more["rescue_metric"], {}, counts)
        check(mq, more["diagonal_rescue"])
        check_matrix_case(sg, mq, more["diagonal_rescue"], {}, counts)
    if "trajectory_6" in more:
        x0 = V(more["probe_start"])
        P = M_fn(act["P"])
        for i, (row, sq, sc) in enumerate(zip(more["trajectory_6"], more["euclidean_squares"], more["scored_values"])):
            xi = M**i * x0
            need(xi == V(row) and xi * xi == sg.QQ(sq) and xi * (P * xi) == sg.QQ(sc), "sage_aux_scored")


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
        check_matrix_case(sg, q, r, more, counts)
    return {"backend": str(sg.version()), "grade": "computational_probe", **counts}
