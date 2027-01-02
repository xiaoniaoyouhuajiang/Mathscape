"""Curated 3F twin pairs for Direction B (Farkas duality & inequality tightness)."""
from fractions import Fraction as Q
from random import Random

from ..core import blind, check, need, prove
from ..quality import SEED
from . import farkas, inequality as ineq


def parameters(seed):
    if seed == SEED:
        return Q(51, 100), 2, 2
    rng = Random(seed)
    return rng.choice((Q(52, 100), Q(53, 100))), rng.choice((2, 3)), rng.choice((2, 3))


def _conflict_relaxation_record(q, shift):
    """Attach a multi-step relaxation DAG (with one unused lemma to prune) so D06
    carries an explicit certified conflict_step == 2 Traceback in its proof!
    """
    base = blind(q)
    act = dict(base["action"])
    act["relaxations"] = [
        {
            "inputs": ["m0"],
            "output": "s1",
            "from": f"a^2 + b^2 + (a - {shift})^2",
            "to": f"2 + (a - {shift})^2",
            "terms": [{"weight": "1/2", "guard": "1", "poly": "a - b"}],
            "quotients": [{"index": 0, "poly": "(1/2)*a + (1/2)*b + 1"}],
            "sample_equal": ["1", "1"],
        },
        {
            "inputs": ["m0"],
            "output": "unused_amgm",
            "from": "a^2 + b^2",
            "to": "2*a*b",
            "terms": [{"weight": "1", "guard": "1", "poly": "a - b"}],
            "sample_equal": ["1", "1"],
        },
        {
            "inputs": ["s1"],
            "output": "target",
            "from": f"2 + (a - {shift})^2",
            "to": "2",
            "terms": [{"weight": "1", "guard": "1", "poly": f"a - {shift}"}],
            "sample_equal": ["2", "0"] if shift == 2 else None,
        },
    ]
    if shift != 2:
        act["relaxations"][-1].pop("sample_equal")
    return prove(q, act)


def auxiliary(kind, q, record):
    if kind == "quant":
        return {"skin": "arbitrage", "boundary_price": "1/2"}
    if kind == "network":
        src_cap = sum((Q(cap) for u, _, cap in q["edges"] if u == q["source"]), Q(0))
        snk_cap = sum((Q(cap) for _, v, cap in q["edges"] if v == q["sink"]), Q(0))
        return {"skin": "flow", "source_out_cap": str(src_cap), "sink_in_cap": str(snk_cap)}
    if kind == "conflict":
        if record["proof"]["source"]["kind"] == "strict_gap":
            true_floor = str(Q(2) + Q(record["proof"]["source"]["gap"]))
            tight_q = dict(q, rhs=true_floor)
            tight_rec = blind(tight_q)
            check(tight_q, tight_rec)
            return {"true_minimum": true_floor, "recentered_tight_proof": tight_rec}
        return {"aligned_point": record["action"]["equality_point"]}
    return {
        "deceptive_passing_points": [["1", "1"], ["2", "2"], ["1", "0"], ["0", "1"]],
    }


def quality_pair(kind, items):
    k1, k2 = [it["proof"]["source"]["kind"] for it in items]
    need(k1 != k2, "no_flip")
    if kind == "quant":
        need([k1, k2] == ["no_arbitrage", "arbitrage"], "expected_quant_flip")
    elif kind == "network":
        need([k1, k2] == ["feasible_flow", "cut_blocked"], "expected_flow_flip")
    elif kind == "conflict":
        need([k1, k2] == ["tight", "strict_gap"], "expected_conflict_flip")
    else:
        need([k1, k2] == ["tight", "counterexample"], "expected_probe_flip")
    return {"focus": kind, "kinds": [k1, k2]}


def groups(seed=SEED):
    hi_price, hi_bridge, shift = parameters(seed)
    low_bridge = hi_bridge - 1
    flow_side = 2 * hi_bridge
    flow_target = 3 * hi_bridge

    specs = [
        ("duality", "quant", [
            {
                "task": farkas.TASK, "field": "Q", "skin": "arbitrage",
                "payoffs": [["1", "1", "1", "1"], ["3", "2", "1", "0"], ["1", "0", "1", "2"]],
                "prices": ["1", "3/2", str(pr)],
            }
            for pr in (hi_price, Q(1, 2))
        ]),
        ("duality", "network", [
            {
                "task": farkas.TASK, "field": "Q", "skin": "flow",
                "n": 4, "source": 0, "sink": 3, "target": str(flow_target),
                "edges": [
                    [0, 1, str(flow_side)],
                    [0, 2, str(hi_bridge)],
                    [1, 2, str(br)],
                    [1, 3, str(hi_bridge)],
                    [2, 3, str(flow_side)],
                ],
            }
            for br in (hi_bridge, low_bridge)
        ]),
        ("tightness", "conflict", [
            {
                "task": ineq.TASK, "field": "Q", "vars": ["a", "b"], "domain": "R_>=0",
                "assumptions": [{"kind": "eq", "poly": "a + b - 2"}],
                "lhs": f"a^2 + b^2 + (a - {s_val})^2", "rhs": "2", "goal": "tightness",
            }
            for s_val in (1, shift)
        ]),
        ("tightness", "probe", [
            {
                "task": ineq.TASK, "field": "Q", "vars": ["a", "b"], "domain": "R_>=0",
                "assumptions": [],
                "lhs": lhs_expr, "rhs": "2*a^2*b + 2*a*b^2", "goal": "tightness",
            }
            for lhs_expr in ("a^4 + b^4 + 2*a*b", "a^4 + b^4 + 2*a^2*b^2")
        ]),
    ]

    index = 1
    for split, kind, questions in specs:
        items = []
        for pos, q in enumerate(questions):
            if kind == "conflict" and pos == 1:
                pub = ineq.parse(q).public()
                record = _conflict_relaxation_record(pub, shift)
            else:
                d = farkas if q["task"] == farkas.TASK else ineq
                pub = d.parse(q).public()
                record = blind(pub)
            check(pub, record)
            items.append({
                "id": f"D{index:02d}",
                "public": pub,
                **record,
                "extra": auxiliary(kind, pub, record),
            })
            index += 1
        yield split, kind, items, quality_pair(kind, items)
