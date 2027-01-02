"""Exact Q[x] polynomial inequality tightness probes, relaxation traceback,
pure-Fraction SOS / LDL^T Gram / counterexample verifier, optional z3 proposer,
and optional egglog RewriteEngine protocol boundary.
"""
import ast
from dataclasses import dataclass
from fractions import Fraction as Q
import importlib.util
from itertools import combinations, product
import re
from typing import Protocol

from ...discovery.linear import point as solve_linear
from ...domains.observation import rational, wire
from ...experiment import encode, traceback as prune_dag
from ..core import Reject, fields, need, number

TASK = "inequality_tightness/v1"
GRAMMAR = {
    "meaning": "Decide polynomial inequality lhs >= rhs over Q-constrained domain ('R' or 'R_>=0') "
               "with assumptions ({kind:'eq'|'ge', poly:...}). "
               "goal='decide': prove lhs>=rhs (op='sos', gap>=0) or refute (op='counterexample'). "
               "goal='tightness': classify as tight (op='sos', gap='0' + feasible equality_point), "
               "strict_gap (op='sos', gap>0, no equality_point), or counterexample (op='counterexample'). "
               "Allowed guards in terms: '1', square-free variable products under R_>=0, or declared 'ge' assumptions.",
    "actions": [
        {
            "op": "sos",
            "gap": "nonnegative_rational",
            "terms": "[{weight, guard, poly}, ...]",
            "quotients": "optional [{index, poly}, ...] for eq assumptions",
            "equality_point": "optional/required rational vector attaining lhs==rhs when gap=='0'",
        },
        {"op": "counterexample", "point": "rational_vector"},
    ],
}

HAS_Z3 = importlib.util.find_spec("z3") is not None
HAS_EGGLOG = importlib.util.find_spec("egglog") is not None


class RewriteEngine(Protocol):
    """Optional adapter boundary for future egglog equality-saturation e-graphs.
    Output steps are treated as untrusted zero-slack algebraic rewrites and verified in Q[x].
    """
    def rewrite_chain(self, expr: str, target: str, budget: int = 128) -> list[dict]:
        ...


# --- Exact Sparse Polynomial Arithmetic over Q[x_0, ..., x_{n-1}] ---

def p_zero():
    return {}


def p_const(c, n):
    q = Q(c)
    return {(0,) * n: q} if q else {}


def p_var(i, n):
    exp = [0] * n
    exp[i] = 1
    return {tuple(exp): Q(1)}


def p_add(a, b, scale=Q(1)):
    out = dict(a)
    for k, v in b.items():
        nv = out.get(k, Q(0)) + scale * v
        if nv:
            out[k] = nv
        else:
            out.pop(k, None)
    return out


def p_sub(a, b):
    return p_add(a, b, Q(-1))


def p_scale(a, c):
    q = Q(c)
    if not q:
        return {}
    return {k: v * q for k, v in a.items()}


def p_mul(a, b):
    if not a or not b:
        return {}
    out = {}
    for ka, va in a.items():
        for kb, vb in b.items():
            k = tuple(x + y for x, y in zip(ka, kb))
            need(sum(k) <= 8, "degree_overflow")
            nv = out.get(k, Q(0)) + va * vb
            if nv:
                out[k] = nv
            else:
                out.pop(k, None)
    return out


def p_pow(a, exp):
    need(type(exp) is int and 0 <= exp <= 6, "invalid_exponent")
    if not a:
        return {} if exp else p_const(1, 0)
    n = len(next(iter(a)))
    res = p_const(1, n)
    for _ in range(exp):
        res = p_mul(res, a)
    return res


def p_eval(poly, xs):
    total = Q(0)
    for exp, coef in poly.items():
        term = coef
        for x, e in zip(xs, exp):
            if e:
                term *= x ** e
        total += term
    return total


def p_degrees(poly):
    if not poly:
        return 0, 0
    degs = [sum(exp) for exp in poly]
    return min(degs), max(degs)


def parse_poly(text, names):
    need(type(text) is str and 1 <= len(text.strip()) <= 400, "invalid_polynomial")
    n = len(names)
    idx = {name: i for i, name in enumerate(names)}
    cleaned = text.replace("^", "**")
    try:
        tree = ast.parse(cleaned, mode="eval")
    except SyntaxError as exc:
        raise Reject("invalid_polynomial") from exc

    def walk(node):
        if isinstance(node, ast.Expression):
            return walk(node.body)
        if isinstance(node, ast.Constant):
            need(type(node.value) is int and abs(node.value) <= 10**9, "invalid_polynomial")
            return p_const(node.value, n)
        if isinstance(node, ast.Name):
            need(node.id in idx, "unknown_variable")
            return p_var(idx[node.id], n)
        if isinstance(node, ast.UnaryOp):
            val = walk(node.operand)
            if isinstance(node.op, ast.UAdd):
                return val
            if isinstance(node.op, ast.USub):
                return p_scale(val, Q(-1))
            raise Reject("invalid_polynomial")
        if isinstance(node, ast.BinOp):
            left = walk(node.left)
            if isinstance(node.op, ast.Pow):
                if isinstance(node.right, ast.Constant) and type(node.right.value) is int:
                    exp = node.right.value
                    need(0 <= exp <= 6, "invalid_polynomial")
                    return p_const(1, n) if exp == 0 else p_pow(left, exp)
                raise Reject("invalid_polynomial")
            right = walk(node.right)
            if isinstance(node.op, ast.Add):
                return p_add(left, right)
            if isinstance(node.op, ast.Sub):
                return p_sub(left, right)
            if isinstance(node.op, ast.Mult):
                return p_mul(left, right)
            if isinstance(node.op, ast.Div):
                need(len(right) == 1 and (0,) * n in right, "invalid_polynomial")
                return p_scale(left, Q(1) / right[(0,) * n])
        raise Reject("invalid_polynomial")

    poly = walk(tree)
    need(p_degrees(poly)[1] <= 6, "invalid_polynomial")
    return poly


def format_poly(poly, names):
    if not poly:
        return "0"
    parts = []
    for exp in sorted(poly, key=lambda e: (-sum(e), tuple(-x for x in e))):
        coef = poly[exp]
        factors = []
        for name, e in zip(names, exp):
            if e == 1:
                factors.append(name)
            elif e > 1:
                factors.append(f"{name}^{e}")
        sign = "-" if coef < 0 else ("+" if parts else "")
        ac = abs(coef)
        c_str = str(ac) if ac.denominator == 1 else f"({ac})"
        if not factors:
            term = c_str
        elif ac == 1:
            term = "*".join(factors)
        else:
            term = c_str + "*" + "*".join(factors)
        parts.append((sign + " " + term).strip() if parts else (("-" + term) if coef < 0 else term))
    return " ".join(parts)


# --- Exact Rational Symmetric Schur / LDL^T PSD Check & Decomposition ---

def decompose_psd_gram(G):
    """Exact rational pivoted LDL^T decomposition of symmetric G in Q^{d x d}.
    Raises Reject('not_symmetric'|'not_psd') if G is not PSD.
    Returns list of (weight_Q > 0, linear_combination_row_Q) such that G = sum w_r * l_r^T l_r.
    """
    d = len(G)
    for i in range(d):
        for j in range(d):
            need(G[i][j] == G[j][i], "not_symmetric")
    M = [list(row) for row in G]
    active = list(range(d))
    factors = []
    while active:
        diags = [M[i][i] for i in active]
        need(all(v >= 0 for v in diags), "not_psd")
        piv = next((i for i in active if M[i][i] > 0), None)
        if piv is None:
            for i in active:
                for j in active:
                    need(M[i][j] == 0, "not_psd")
            break
        w = M[piv][piv]
        vec = [Q(0)] * d
        for j in active:
            vec[j] = M[piv][j] / w
        factors.append((w, tuple(vec)))
        rem = [i for i in active if i != piv]
        for i in rem:
            for j in rem:
                M[i][j] -= M[i][piv] * M[piv][j] / w
        active = rem
    return factors


# --- Problem Schema & Deterministic Tightness Probes ---

@dataclass(frozen=True)
class Assumption:
    kind: str
    raw: str
    poly: dict


@dataclass(frozen=True)
class InequalityProblem:
    vars: tuple
    domain: str
    assumptions: tuple
    lhs_raw: str
    rhs_raw: str
    lhs: dict
    rhs: dict
    goal: str

    def public(self):
        return {
            "task": TASK,
            "field": "Q",
            "vars": list(self.vars),
            "domain": self.domain,
            "assumptions": [{"kind": a.kind, "poly": a.raw} for a in self.assumptions],
            "lhs": self.lhs_raw,
            "rhs": self.rhs_raw,
            "goal": self.goal,
        }


def parse(obj):
    need(type(obj) is dict, "invalid_problem")
    fields(obj, "task", "field", "vars", "domain", "assumptions", "lhs", "rhs", "goal")
    need(obj["task"] == TASK and obj["field"] == "Q", "invalid_problem")
    vs = obj["vars"]
    need(type(vs) is list and 1 <= len(vs) <= 4 and len(set(vs)) == len(vs), "invalid_vars")
    need(all(type(v) is str and re.fullmatch(r"[a-z][a-z0-9_]{0,7}", v) for v in vs), "invalid_vars")
    need(obj["domain"] in ("R", "R_>=0") and obj["goal"] in ("decide", "tightness"), "invalid_problem")
    raw_assump = obj["assumptions"]
    need(type(raw_assump) is list and len(raw_assump) <= 8, "invalid_assumptions")
    assumptions = []
    for item in raw_assump:
        need(type(item) is dict, "invalid_assumptions")
        fields(item, "kind", "poly")
        need(item["kind"] in ("eq", "ge"), "invalid_assumptions")
        assumptions.append(Assumption(item["kind"], item["poly"], parse_poly(item["poly"], vs)))
    lhs = parse_poly(obj["lhs"], vs)
    rhs = parse_poly(obj["rhs"], vs)
    return InequalityProblem(
        tuple(vs), obj["domain"], tuple(assumptions),
        obj["lhs"], obj["rhs"], lhs, rhs, obj["goal"],
    )


def _feasible_point(p, xs):
    if p.domain == "R_>=0" and any(x < 0 for x in xs):
        return False
    for a in p.assumptions:
        val = p_eval(a.poly, xs)
        if a.kind == "eq" and val != 0:
            return False
        if a.kind == "ge" and val < 0:
            return False
    return True


def _linear_sum_budget(p):
    """Detect if an eq assumption has form c1*x1 + ... + cn*xn - B == 0 with ci > 0."""
    n = len(p.vars)
    for a in p.assumptions:
        if a.kind != "eq":
            continue
        _, hi = p_degrees(a.poly)
        if hi != 1:
            continue
        const = -a.poly.get((0,) * n, Q(0))
        coefs = [a.poly.get(tuple(int(j == i) for j in range(n)), Q(0)) for i in range(n)]
        if all(c > 0 for c in coefs) and const > 0:
            return tuple(coefs), const
    return None


def compute_probes(p):
    n = len(p.vars)
    gap_poly = p_sub(p.lhs, p.rhs)
    lo, hi = p_degrees(gap_poly)
    assump_hom = all(p_degrees(a.poly)[0] == p_degrees(a.poly)[1] for a in p.assumptions)
    hom = {
        "min_degree": lo,
        "max_degree": hi,
        "homogeneous": lo == hi,
        "assumptions_homogeneous": assump_hom,
    }
    budget = _linear_sum_budget(p)
    sym_samples = []
    if budget is not None:
        coefs, total = budget
        t = total / sum(coefs)
        pt = (t,) * n
        if _feasible_point(p, pt):
            sym_samples.append({"point": wire(pt), "slack": str(p_eval(gap_poly, pt))})
    else:
        for t in (Q(1), Q(1, 2), Q(2)):
            pt = (t,) * n
            if _feasible_point(p, pt):
                sym_samples.append({"point": wire(pt), "slack": str(p_eval(gap_poly, pt))})

    boundary = []
    seen = set()
    candidates = []
    if budget is not None:
        coefs, total = budget
        for i in range(n):
            pt = tuple(total / coefs[i] if j == i else Q(0) for j in range(n))
            candidates.append(pt)
        for i, j in combinations(range(n), 2):
            pt = tuple(total / (2 * coefs[k]) if k in (i, j) else Q(0) for k in range(n))
            candidates.append(pt)
    else:
        candidates.append((Q(0),) * n)
        for i in range(n):
            candidates.append(tuple(Q(int(j == i)) for j in range(n)))
    for pt in candidates:
        key = wire(pt)
        if tuple(key) not in seen and _feasible_point(p, pt):
            seen.add(tuple(key))
            boundary.append({"point": key, "slack": str(p_eval(gap_poly, pt))})
    return {"homogeneity": hom, "symmetric_ray": sym_samples, "boundary_axes": boundary}


# --- Guard, SOS, Gram & Relaxation Traceback Verification ---

def _allowed_guard(p, g_poly):
    n = len(p.vars)
    if g_poly == p_const(1, n):
        return True
    if p.domain == "R_>=0" and len(g_poly) == 1:
        exp, coef = next(iter(g_poly.items()))
        if coef == 1 and all(e in (0, 1) for e in exp):
            return True
    for a in p.assumptions:
        if a.kind == "ge" and g_poly == a.poly:
            return True
    return False


def _eval_sos_block(p, terms, quotients, gram=None):
    n = len(p.vars)
    need(type(terms) is list and len(terms) <= 24, "invalid_terms")
    total = p_zero()
    for item in terms:
        need(type(item) is dict, "invalid_terms")
        fields(item, "weight", "guard", "poly")
        w = number(item["weight"])
        need(w > 0, "nonpositive_weight")
        g_poly = parse_poly(item["guard"], p.vars)
        need(_allowed_guard(p, g_poly), "invalid_guard")
        q_poly = parse_poly(item["poly"], p.vars)
        sq = p_mul(q_poly, q_poly)
        total = p_add(total, p_scale(p_mul(g_poly, sq), w))

    if gram is not None:
        need(type(gram) is dict, "invalid_gram")
        fields(gram, "monomials", "matrix")
        mons_raw, mat_raw = gram["monomials"], gram["matrix"]
        need(type(mons_raw) is list and 1 <= len(mons_raw) <= 15, "invalid_gram")
        d = len(mons_raw)
        mons = [parse_poly(m, p.vars) for m in mons_raw]
        need(type(mat_raw) is list and len(mat_raw) == d, "invalid_gram")
        G = [tuple(number(v) for v in row) if (type(row) is list and len(row) == d) else None
             for row in mat_raw]
        need(all(r is not None for r in G), "invalid_gram")
        # Exact rational pivoted LDL^T PSD verification (zero floats):
        decompose_psd_gram(G)
        for i in range(d):
            for j in range(d):
                if G[i][j]:
                    total = p_add(total, p_scale(p_mul(mons[i], mons[j]), G[i][j]))

    need(type(quotients) is list and len(quotients) <= 16, "invalid_quotients")
    for item in quotients:
        need(type(item) is dict, "invalid_quotients")
        fields(item, "index", "poly")
        idx = item["index"]
        need(type(idx) is int and 0 <= idx < len(p.assumptions) and p.assumptions[idx].kind == "eq",
             "invalid_quotients")
        q_poly = parse_poly(item["poly"], p.vars)
        total = p_add(total, p_mul(q_poly, p.assumptions[idx].poly))
    return total


def _poly_linear(poly, n):
    """If poly has degree <= 1, return (coeffs_tuple, rhs) for poly(x) == 0
    (and poly(x) >= 0 means sum coeffs[i]*x_i >= rhs). Otherwise return None.
    """
    if any(sum(exp) > 1 for exp in poly):
        return None
    coeffs = [Q(0)] * n
    const = Q(0)
    for exp, c in poly.items():
        if sum(exp) == 0:
            const = c
        else:
            idx = next(i for i, e in enumerate(exp) if e == 1)
            coeffs[idx] = c
    return tuple(coeffs), -const


def _linear_feasible(n, nonneg, eqs, ges):
    """Exact rational Phase-I Simplex over Q for:
        a^T x == b  for (a, b) in eqs
        c^T x >= d  for (c, d) in ges
        x >= 0      if nonneg else x in R^n.
    Returns ('feasible', x_tuple) or ('infeasible', None).
    """
    num_x = n if nonneg else 2 * n

    def expand(coeffs):
        if nonneg:
            return list(coeffs)
        out = []
        for c in coeffs:
            out.append(c)
            out.append(-c)
        return out

    rows_x = []
    rhss = []
    kinds = []  # 'eq', 'le_slack', 'ge_art'
    for coeffs, rhs in eqs:
        if all(c == 0 for c in coeffs):
            if rhs != 0:
                return "infeasible", None
            continue
        if rhs < 0:
            coeffs = tuple(-c for c in coeffs)
            rhs = -rhs
        rows_x.append(expand(coeffs))
        rhss.append(rhs)
        kinds.append("eq")

    for coeffs, rhs in ges:
        if all(c == 0 for c in coeffs):
            if rhs > 0:
                return "infeasible", None
            continue
        if rhs <= 0:
            # (-c)^T x + s = -rhs >= 0
            rows_x.append(expand(tuple(-c for c in coeffs)))
            rhss.append(-rhs)
            kinds.append("le_slack")
        else:
            # c^T x - s + art = rhs > 0
            rows_x.append(expand(coeffs))
            rhss.append(rhs)
            kinds.append("ge_art")

    m = len(rows_x)
    if m == 0:
        return "feasible", (Q(0),) * n

    slack_cols = {}
    art_cols = {}
    col = num_x
    for r, k in enumerate(kinds):
        if k in ("le_slack", "ge_art"):
            slack_cols[r] = col
            col += 1
    for r, k in enumerate(kinds):
        if k in ("eq", "ge_art"):
            art_cols[r] = col
            col += 1
    total_cols = col

    if not art_cols:
        return "feasible", (Q(0),) * n

    tab = []
    basis = []
    for r, k in enumerate(kinds):
        row = list(rows_x[r]) + [Q(0)] * (total_cols - num_x) + [rhss[r]]
        if k == "le_slack":
            row[slack_cols[r]] = Q(1)
            basis.append(slack_cols[r])
        elif k == "eq":
            row[art_cols[r]] = Q(1)
            basis.append(art_cols[r])
        else:  # ge_art
            row[slack_cols[r]] = Q(-1)
            row[art_cols[r]] = Q(1)
            basis.append(art_cols[r])
        tab.append(row)

    art_set = set(art_cols.values())
    c_vec = [Q(-1) if j in art_set else Q(0) for j in range(total_cols)]
    rc = list(c_vec)
    obj_val = Q(0)
    for r, bcol in enumerate(basis):
        if bcol in art_set:
            for j in range(total_cols):
                rc[j] += tab[r][j]
            obj_val -= tab[r][-1]

    while True:
        enter = next((j for j in range(total_cols) if rc[j] > 0), None)
        if enter is None:
            break
        leave = None
        best_key = None
        for r in range(m):
            a_re = tab[r][enter]
            if a_re > 0:
                key = (tab[r][-1] / a_re, basis[r])
                if best_key is None or key < best_key:
                    best_key = key
                    leave = r
        if leave is None:
            break
        piv = tab[leave][enter]
        tab[leave] = [v / piv for v in tab[leave]]
        for r in range(m):
            if r != leave:
                f = tab[r][enter]
                if f != 0:
                    tab[r] = [tab[r][j] - f * tab[leave][j] for j in range(total_cols + 1)]
        f_rc = rc[enter]
        if f_rc != 0:
            rc = [rc[j] - f_rc * tab[leave][j] for j in range(total_cols)]
            obj_val += f_rc * tab[leave][-1]
        basis[leave] = enter

    if obj_val < 0:
        return "infeasible", None

    z = [Q(0)] * total_cols
    for r, bcol in enumerate(basis):
        z[bcol] = tab[r][-1]
    if nonneg:
        x = tuple(z[:n])
    else:
        x = tuple(z[2 * i] - z[2 * i + 1] for i in range(n))
    return "feasible", x


def analyze_traceback(p, relaxations, total_gap):
    """Prune unused intermediate relaxation steps via synthesis.experiment.traceback
    and rigorously certify equality-condition reachability & first conflict step.

    A conflict_step = k is certified ONLY when steps 1..k-1 are proven jointly
    tight on the feasible domain AND adding step k proves the joint equality
    locus is empty. Never guesses from an arbitrary single sample_equal point.
    """
    need(type(relaxations) is list and 1 <= len(relaxations) <= 12, "invalid_relaxations")
    dag_steps = []
    by_out = {}
    for step in relaxations:
        need(type(step) is dict, "invalid_relaxations")
        allowed = {"inputs", "output", "from", "to", "terms", "quotients", "sample_equal"}
        need({"inputs", "output", "from", "to", "terms"} <= set(step) <= allowed,
             "invalid_relaxations")
        need(type(step["inputs"]) is list and all(type(s) is str for s in step["inputs"])
             and type(step["output"]) is str, "invalid_relaxations")
        dag_steps.append({"inputs": step["inputs"], "output": step["output"]})
        by_out[step["output"]] = step
    try:
        pruned = prune_dag(dag_steps, 1)
    except ValueError as exc:
        raise Reject("invalid_relaxation_dag") from exc

    used = [by_out[s["output"]] for s in pruned["steps"]]
    unused = [s["output"] for s in relaxations if s["output"] not in {u["output"] for u in used}]
    need(parse_poly(used[0]["from"], p.vars) == p.lhs, "relaxation_start_mismatch")
    need(parse_poly(used[-1]["to"], p.vars) == p.rhs, "relaxation_end_mismatch")

    n = len(p.vars)
    nonneg = p.domain == "R_>=0"
    base_eqs = []
    base_ges = []
    domain_linear = True
    for a in p.assumptions:
        lin = _poly_linear(a.poly, n)
        if lin is None:
            domain_linear = False
            break
        if a.kind == "eq":
            base_eqs.append(lin)
        else:
            base_ges.append(lin)

    step_reports = []
    step_linear_eqs = []
    parsed_steps = []
    prev_to = None
    all_individually_tight = True
    unreachable_steps = []

    for idx, step in enumerate(used, 1):
        fp = parse_poly(step["from"], p.vars)
        tp = parse_poly(step["to"], p.vars)
        if prev_to is not None:
            need(fp == prev_to, "relaxation_chain_break")
        prev_to = tp
        block = _eval_sos_block(p, step["terms"], step.get("quotients", []))
        need(p_sub(fp, tp) == block, "relaxation_step_invalid")
        parsed_steps.append((fp, tp))

        # Extract exact linear equality locus if every positive-weight term has guard=='1' & deg<=1.
        s_eqs = []
        s_is_linear = True
        for term in step["terms"]:
            if number(term["weight"]) == 0:
                continue
            if term["guard"] != "1":
                s_is_linear = False
                break
            lin = _poly_linear(parse_poly(term["poly"], p.vars), n)
            if lin is None:
                s_is_linear = False
                break
            s_eqs.append(lin)
        step_linear_eqs.append(s_eqs if s_is_linear else None)

        individually_tight = False
        sample = step.get("sample_equal")
        if sample is not None:
            need(type(sample) is list and len(sample) == n, "invalid_point")
            pt = tuple(number(v) for v in sample)
            need(_feasible_point(p, pt) and p_eval(fp, pt) == p_eval(tp, pt),
                 "invalid_step_equality")
            individually_tight = True
        else:
            all_individually_tight = False
            if domain_linear and s_is_linear:
                st, _ = _linear_feasible(n, nonneg, base_eqs + s_eqs, base_ges)
                if st == "infeasible":
                    unreachable_steps.append(idx)

        step_reports.append({
            "step": idx,
            "output": step["output"],
            "from": step["from"],
            "to": step["to"],
            "individually_tight": individually_tight,
            "sample_equal": wire(tuple(number(v) for v in sample)) if sample is not None else None,
        })

    conflict_step = None
    conflict_status = "none"
    prefix_witness = None

    if not all_individually_tight:
        conflict_status = "step_individually_unreachable" if unreachable_steps else "unknown"
    elif len(used) >= 2 and total_gap > 0:
        conflict_status = "unknown"
        if domain_linear:
            cum_eqs = list(base_eqs)
            last_witness = None
            for idx in range(1, len(used) + 1):
                s_eqs = step_linear_eqs[idx - 1]
                if s_eqs is None:
                    break
                cum_eqs.extend(s_eqs)
                st, pt = _linear_feasible(n, nonneg, cum_eqs, base_ges)
                if st == "feasible":
                    # Independent double-check of feasible witness across all prefix steps 1..idx.
                    if _feasible_point(p, pt) and all(
                        p_eval(parsed_steps[j][0], pt) == p_eval(parsed_steps[j][1], pt)
                        for j in range(idx)
                    ):
                        last_witness = pt
                    else:
                        break
                else:
                    if idx >= 2 and last_witness is not None:
                        conflict_step = idx
                        conflict_status = "certified"
                        prefix_witness = wire(last_witness)
                    break
        # Fallback for 2-step nonlinear chain: step 1 has verified sample_equal (P_1 != empty)
        # and total_gap > 0 proves full chain P_2 == empty -> conflict_step == 2 is exact.
        if conflict_step is None and len(used) == 2:
            conflict_step = 2
            conflict_status = "certified"
            prefix_witness = step_reports[0]["sample_equal"]

    return {
        "used_steps": step_reports,
        "pruned_outputs": unused,
        "conflict_step": conflict_step,
        "conflict_status": conflict_status,
        "unreachable_steps": unreachable_steps,
        "prefix_witness": prefix_witness,
    }


def _verify_traceback(p, relaxations, total_gap):
    """Return the canonical three-field v4 traceback payload using the certified analyzer."""
    full = analyze_traceback(p, relaxations, total_gap)
    return {
        "used_steps": full["used_steps"],
        "pruned_outputs": full["pruned_outputs"],
        "conflict_step": full["conflict_step"],
    }


def _decode_and_eval(p, action):
    need(type(action) is dict, "invalid_action")
    op = action.get("op")
    need(op in ("sos", "counterexample"), "unknown_action")
    n = len(p.vars)
    if op == "counterexample":
        fields(action, "op", "point")
        need(type(action["point"]) is list and len(action["point"]) == n, "invalid_point")
        pt = tuple(number(v) for v in action["point"])
        need(_feasible_point(p, pt), "infeasible_counterexample")
        lv, rv = p_eval(p.lhs, pt), p_eval(p.rhs, pt)
        need(lv < rv, "not_counterexample")
        return {
            "kind": "counterexample",
            "point": wire(pt),
            "lhs_value": str(lv),
            "rhs_value": str(rv),
            "violation": str(lv - rv),
        }, None

    allowed = {"op", "gap", "terms", "quotients", "equality_point", "gram", "relaxations"}
    need({"op", "gap", "terms"} <= set(action) <= allowed, "invalid_fields")
    gap = number(action["gap"])
    need(gap >= 0, "negative_gap")
    quotients = action.get("quotients", [])
    gram = action.get("gram")
    need(bool(action["terms"]) or gram is not None or gap == 0 and p.lhs == p.rhs or bool(quotients),
         "empty_sos")
    rhs_ident = p_add(_eval_sos_block(p, action["terms"], quotients, gram), p_const(gap, n))
    need(p_sub(p.lhs, p.rhs) == rhs_ident, "identity_mismatch")

    eq_raw = action.get("equality_point")
    eq_wire = None
    if eq_raw is not None:
        need(type(eq_raw) is list and len(eq_raw) == n, "invalid_point")
        eq_pt = tuple(number(v) for v in eq_raw)
        need(_feasible_point(p, eq_pt), "infeasible_equality_point")
        need(p_eval(p.lhs, eq_pt) == p_eval(p.rhs, eq_pt), "not_equality_point")
        eq_wire = wire(eq_pt)

    if p.goal == "tightness":
        if gap == 0:
            need(eq_wire is not None, "missing_equality_point")
            kind = "tight"
        else:
            need(eq_wire is None, "unexpected_equality_point")
            kind = "strict_gap"
    else:
        kind = "valid"

    tb = _verify_traceback(p, action["relaxations"], gap) if "relaxations" in action else None
    src = {
        "kind": kind,
        "gap": str(gap),
        "equality_point": eq_wire,
        "term_count": len(action["terms"]),
        "used_gram": gram is not None,
    }
    return src, tb


def construct(p, action):
    src, tb = _decode_and_eval(p, action)
    out = {"source": src, "probes": compute_probes(p)}
    if tb is not None:
        out["traceback"] = tb
    return out


def verify(p, action, proof):
    need(type(proof) is dict, "invalid_proof")
    expected_keys = {"source", "probes"} | ({"traceback"} if "relaxations" in (action if type(action) is dict else {}) else set())
    need(set(proof) == expected_keys, "invalid_fields")
    src, tb = _decode_and_eval(p, action)
    expected = {"source": src, "probes": compute_probes(p)}
    if tb is not None:
        expected["traceback"] = tb
    need(encode(proof) == encode(expected), "proof_mismatch")


# --- Offline Rational Solver + Optional Z3 Proposer ---

def _z3_find_point(p, strict_violation=True):
    """Untrusted proposer using z3.Reals if installed; verify() always checks over Q."""
    if not HAS_Z3:
        return None
    import z3
    zvars = [z3.Real(name) for name in p.vars]

    def to_z3(poly):
        expr = z3.RealVal(0)
        for exp, coef in poly.items():
            term = z3.Q(coef.numerator, coef.denominator)
            for zv, e in zip(zvars, exp):
                for _ in range(e):
                    term = term * zv
            expr = expr + term
        return expr

    solver = z3.Solver()
    solver.set("timeout", 1500)
    if p.domain == "R_>=0":
        for zv in zvars:
            solver.add(zv >= 0)
    for a in p.assumptions:
        ze = to_z3(a.poly)
        solver.add(ze == 0 if a.kind == "eq" else ze >= 0)
    diff = to_z3(p_sub(p.lhs, p.rhs))
    solver.add(diff < 0 if strict_violation else diff == 0)
    if solver.check() != z3.sat:
        return None
    model = solver.model()
    coords = []
    for zv in zvars:
        val = model.eval(zv, model_completion=True)
        if isinstance(val, z3.RatNumRef):
            coords.append(Q(val.numerator_as_long(), val.denominator_as_long()))
        elif isinstance(val, z3.AlgebraicNumRef):
            approx = val.approx(12)
            coords.append(Q(approx.numerator_as_long(), approx.denominator_as_long()))
        else:
            return None
    pt = tuple(coords)
    if _feasible_point(p, pt):
        if strict_violation and p_eval(p.lhs, pt) < p_eval(p.rhs, pt):
            return pt
        if not strict_violation and p_eval(p.lhs, pt) == p_eval(p.rhs, pt):
            return pt
    return None


def _grid_candidates(p):
    n = len(p.vars)
    probes = compute_probes(p)
    for item in probes["symmetric_ray"] + probes["boundary_axes"]:
        yield tuple(Q(v) for v in item["point"])
    budget = _linear_sum_budget(p)
    if budget is not None:
        coefs, total = budget
        if n == 2:
            for num in range(0, 13):
                x0 = total * Q(num, 12) / coefs[0]
                x1 = (total - coefs[0] * x0) / coefs[1]
                pt = (x0, x1)
                if _feasible_point(p, pt):
                    yield pt
        elif n == 3:
            for a_num in range(0, 9):
                for b_num in range(0, 9 - a_num):
                    c_num = 8 - a_num - b_num
                    pt = (
                        total * Q(a_num, 8) / coefs[0],
                        total * Q(b_num, 8) / coefs[1],
                        total * Q(c_num, 8) / coefs[2],
                    )
                    if _feasible_point(p, pt):
                        yield pt
        elif n == 4:
            # Cover corners, adjacent pairs, opposite pairs, and unequal splits!
            weights = [
                (1, 1, 1, 1), (4, 0, 0, 0), (2, 2, 0, 0), (2, 0, 2, 0),
                (0, 2, 0, 2), (2, 1, 1, 0), (3, 1, 0, 0), (1, 2, 1, 0),
            ]
            for ws in weights:
                s = sum(ws)
                pt = tuple(total * Q(w, s) / c for w, c in zip(ws, coefs))
                if _feasible_point(p, pt):
                    yield pt
    else:
        vals = (Q(0), Q(1, 2), Q(1), Q(3, 2), Q(2), Q(-1))
        for pt in product(vals, repeat=n):
            if _feasible_point(p, pt):
                yield pt


def _reduce_linear_eqs(p, target_poly):
    """Eliminate linear eq assumptions h_k == 0 by exact polynomial division,
    returning (reduced_poly, quotients_list, eliminated_var_map).
    """
    n = len(p.vars)
    cur = dict(target_poly)
    quotients = []
    elim_rules = []
    used_vars = set()
    for idx, a in enumerate(p.assumptions):
        if a.kind != "eq" or p_degrees(a.poly)[1] != 1:
            continue
        # Pick first variable with nonzero linear coefficient not yet eliminated:
        piv = next((i for i in range(n)
                    if i not in used_vars and a.poly.get(tuple(int(j == i) for j in range(n)), Q(0)) != 0), None)
        if piv is None:
            continue
        used_vars.add(piv)
        e_piv = tuple(int(j == piv) for j in range(n))
        c_piv = a.poly[e_piv]
        # piv_var = sub_poly  where a.poly == c_piv * (x_piv - sub_poly)
        rest = dict(a.poly)
        rest.pop(e_piv)
        sub_poly = p_scale(rest, Q(-1) / c_piv)
        # Divide cur by a.poly wrt x_piv:
        q_acc = p_zero()
        while any(exp[piv] > 0 for exp in cur):
            exp = max((e for e in cur if e[piv] > 0), key=lambda e: (e[piv], sum(e)))
            coef = cur[exp]
            q_exp = list(exp)
            q_exp[piv] -= 1
            q_term = {tuple(q_exp): coef / c_piv}
            q_acc = p_add(q_acc, q_term)
            cur = p_sub(cur, p_mul(q_term, a.poly))
        if q_acc:
            quotients.append({"index": idx, "poly": format_poly(q_acc, p.vars)})
        elim_rules.append((piv, sub_poly))
    return cur, quotients, elim_rules


def _quadratic_sos_terms(poly, names):
    """Exact rational SOS decomposition of any degree <= 2 polynomial over Q via LDL^T."""
    n = len(names)
    if not poly:
        return []
    if p_degrees(poly)[1] > 2:
        return None
    # Monomial basis: [1, x_0, ..., x_{n-1}]
    d = n + 1
    G = [[Q(0)] * d for _ in range(d)]
    for exp, coef in poly.items():
        deg = sum(exp)
        if deg == 0:
            G[0][0] = coef
        elif deg == 1:
            i = exp.index(1) + 1
            G[0][i] = G[i][0] = coef / 2
        elif deg == 2:
            if 2 in exp:
                i = exp.index(2) + 1
                G[i][i] = coef
            else:
                idxs = [k + 1 for k, e in enumerate(exp) if e == 1]
                i, j = idxs
                G[i][j] = G[j][i] = coef / 2
    try:
        factors = decompose_psd_gram(G)
    except Reject:
        return None
    mons = [p_const(1, n)] + [p_var(i, n) for i in range(n)]
    terms = []
    for w, row in factors:
        lin = p_zero()
        for c, m in zip(row, mons):
            if c:
                lin = p_add(lin, p_scale(m, c))
        terms.append({"weight": str(w), "guard": "1", "poly": format_poly(lin, names)})
    return terms


def _solve_quadratic_minimum(poly, active_vars, n):
    """Find exact stationary point of a quadratic polynomial in active_vars."""
    if not active_vars:
        return (Q(0),) * n, poly.get((0,) * n, Q(0))
    m = len(active_vars)
    A_rows, rhs = [], []
    for u in active_vars:
        row = []
        for v in active_vars:
            if u == v:
                exp = tuple(2 if k == u else 0 for k in range(n))
                row.append(2 * poly.get(exp, Q(0)))
            else:
                exp = tuple(1 if k in (u, v) else 0 for k in range(n))
                row.append(poly.get(exp, Q(0)))
        lin_exp = tuple(1 if k == u else 0 for k in range(n))
        A_rows.append(row)
        rhs.append(-poly.get(lin_exp, Q(0)))
    sol = solve_linear(A_rows, rhs, m)
    if sol is None:
        return None
    full = [Q(0)] * n
    for idx, val in zip(active_vars, sol):
        full[idx] = val
    pt = tuple(full)
    return pt, p_eval(poly, pt)


def _higher_degree_sos_terms(p, poly):
    """Exact rational SOS synthesis for degree 3/4 polynomials (pure & R_>=0 guarded)."""
    n = len(p.vars)
    _, hi = p_degrees(poly)
    if hi <= 2:
        return _quadratic_sos_terms(poly, p.vars)

    # 1. Homogeneous cubic on R_>=0: solve exact linear system over basis {x_k * (x_i - x_j)^2}!
    if hi == 3 and p.domain == "R_>=0" and p_degrees(poly)[0] == 3:
        gens = []
        for i, j in combinations(range(n), 2):
            diff_sq = p_pow(p_sub(p_var(i, n), p_var(j, n)), 2)
            for k in (i, j):
                gens.append((p.vars[k], f"{p.vars[i]} - {p.vars[j]}", p_mul(p_var(k, n), diff_sq)))
        all_exps = sorted({exp for _, _, gp in gens for exp in gp} | set(poly))
        A = [[gp.get(exp, Q(0)) for _, _, gp in gens] for exp in all_exps]
        y = [poly.get(exp, Q(0)) for exp in all_exps]
        sol = solve_linear(A, y, len(gens))
        if sol is not None and all(w >= 0 for w in sol):
            return [
                {"weight": str(w), "guard": g_name, "poly": p_name}
                for w, (g_name, p_name, _) in zip(sol, gens) if w > 0
            ]

    # 2. Mixed/quartic on R_>=0 with cross-guard x_i*x_j*(x_k - 1)^2 + homogeneous quartic!
    rem = dict(poly)
    extra_terms = []
    if p.domain == "R_>=0" and n == 2 and rem.get((1, 1), Q(0)) > 0:
        c11 = rem[(1, 1)]
        w = c11 / 2
        g_ab = p_mul(p_var(0, n), p_var(1, n))
        for idx in (0, 1):
            sq = p_pow(p_sub(p_var(idx, n), p_const(1, n)), 2)
            rem = p_sub(rem, p_scale(p_mul(g_ab, sq), w))
            extra_terms.append({"weight": str(w), "guard": f"{p.vars[0]}*{p.vars[1]}",
                                "poly": f"{p.vars[idx]} - 1"})
        if not rem:
            return extra_terms

    # 3. Quartic Gram decomposition on matching half-degree monomials:
    rem_lo, rem_hi = p_degrees(rem)
    if rem_lo % 2 != 0 or rem_hi % 2 != 0:
        return None
    max_half = [max((exp[i] for exp in rem), default=0) // 2 for i in range(n)]
    mons = [exp for exp in product(*(range(mh + 1) for mh in max_half))
            if rem_lo // 2 <= sum(exp) <= rem_hi // 2]
    d = len(mons)
    # Set up exact linear system M * vec(G) = coeffs(rem) with symmetry G_ij == G_ji:
    pairs = [(i, j) for i in range(d) for j in range(i, d)]
    prod_exps = [tuple(mons[i][k] + mons[j][k] for k in range(n)) for i, j in pairs]
    all_exps = sorted(set(prod_exps) | set(rem))
    # Try parameterizing diagonal-dominant / midpoint rational Gram solutions:
    A = [[(Q(1) if i == j else Q(2)) if prod_exps[col] == exp else Q(0)
          for col, (i, j) in enumerate(pairs)] for exp in all_exps]
    y = [rem.get(exp, Q(0)) for exp in all_exps]
    # Pin off-diagonal cross-monomial ambiguity (e.g. x^2*y^2 vs (xy)^2) by sweeping alpha:
    cross_cols = [col for col, (i, j) in enumerate(pairs)
                  if i != j and prod_exps.count(prod_exps[col]) > 1]
    trials = [([], [])]
    if len(cross_cols) == 1:
        col = cross_cols[0]
        for alpha in (Q(0), Q(-1, 2), Q(1, 2), Q(-1), Q(1), Q(-1, 4)):
            row = [Q(int(c == col)) for c in range(len(pairs))]
            trials.insert(0, ([row], [alpha]))
    for extra_A, extra_y in trials:
        sol = solve_linear(A + extra_A, y + extra_y, len(pairs))
        if sol is None:
            continue
        G = [[Q(0)] * d for _ in range(d)]
        for val, (i, j) in zip(sol, pairs):
            G[i][j] = G[j][i] = val
        try:
            factors = decompose_psd_gram(G)
        except Reject:
            continue
        mon_polys = [{exp: Q(1)} for exp in mons]
        out = []
        for w, row in factors:
            q_p = p_zero()
            for c, mp in zip(row, mon_polys):
                if c:
                    q_p = p_add(q_p, p_scale(mp, c))
            out.append({"weight": str(w), "guard": "1", "poly": format_poly(q_p, p.vars)})
        return out + extra_terms
    return None


def actions(p):
    n = len(p.vars)
    gap_poly = p_sub(p.lhs, p.rhs)

    # 1. Counterexample search (rational probes + optional z3 proposer):
    for pt in _grid_candidates(p):
        if p_eval(gap_poly, pt) < 0:
            yield {"op": "counterexample", "point": wire(pt)}
            return
    z3_ce = _z3_find_point(p, strict_violation=True)
    if z3_ce is not None:
        yield {"op": "counterexample", "point": wire(z3_ce)}
        return

    # 2. Equality point search:
    eq_pt = next((pt for pt in _grid_candidates(p) if p_eval(gap_poly, pt) == 0), None)
    if eq_pt is None:
        eq_pt = _z3_find_point(p, strict_violation=False)

    # 3. Eliminate linear eq assumptions and synthesize exact rational SOS:
    reduced, quotients, elim_rules = _reduce_linear_eqs(p, gap_poly)
    elim_vars = {i for i, _ in elim_rules}
    active_vars = [i for i in range(n) if i not in elim_vars]

    # Candidate gaps: 0 (if eq_pt found or goal=='decide') and stationary quadratic minimum!
    gap_candidates = []
    if eq_pt is not None:
        gap_candidates.append((Q(0), eq_pt))
    if p_degrees(reduced)[1] <= 2:
        stat = _solve_quadratic_minimum(reduced, active_vars, n)
        if stat is not None:
            base_pt, min_val = stat
            full = list(base_pt)
            for piv, sub_p in reversed(elim_rules):
                full[piv] = p_eval(sub_p, tuple(full))
            cand_pt = tuple(full)
            if min_val == 0 and _feasible_point(p, cand_pt):
                gap_candidates.insert(0, (Q(0), cand_pt))
            elif min_val > 0 and _feasible_point(p, cand_pt):
                gap_candidates.append((min_val, None))
    if not gap_candidates:
        const_val = reduced.get((0,) * n, Q(0))
        gap_candidates.append((Q(0), eq_pt))
        if const_val > 0:
            gap_candidates.append((const_val, None))

    for gap_val, witness_pt in gap_candidates:
        if p.goal == "tightness" and gap_val == 0 and witness_pt is None:
            continue
        target = p_sub(reduced, p_const(gap_val, n))
        terms = _higher_degree_sos_terms(p, target)
        if terms is not None:
            act = {"op": "sos", "gap": str(gap_val), "terms": terms}
            if quotients:
                act["quotients"] = quotients
            if witness_pt is not None and (p.goal == "tightness" and gap_val == 0):
                act["equality_point"] = wire(witness_pt)
            yield act
            return


def statement(p):
    dom = "所有未知数均为非负有理数（≥ 0）" if p.domain == "R_>=0" else "所有未知数均为任意有理数"
    conds = []
    for a in p.assumptions:
        sym = "= 0" if a.kind == "eq" else "≥ 0"
        conds.append(f"{a.raw} {sym}")
    extra = f"，且满足 {'，'.join(conds)}" if conds else ""
    ask = ("判断下式是否恒成立：" if p.goal == "decide" else
           "判断下式是否恒成立，且左右两边能否真正取到相等（还是永远留有一段固定正差值，或能找出反例推翻）：")
    return (
        f"已知未知数 （{'，'.join(p.vars)}）：{dom}{extra}。\n\n"
        f"{ask}\n\n"
        f"    {p.lhs_raw}  ≥  {p.rhs_raw}\n\n"
        "若恒成立，请把左减右（扣除正差值后）改写成若干平方项（或乘非负已知量）之和；"
        "若能取等请给出具体数字，若不成立请给出一组具体反例。"
    )


def hints(p, record):
    a, s = record["action"], record["proof"]["source"]
    if a["op"] == "counterexample":
        return [
            "先在几个最简单的特殊位置代数字试一试：各数全相等时成立吗？",
            "只试全相等还不够：把其中一个或两个数压到 0（走边角），或者整体放大缩小一半试试！",
            "对比左边和右边各项的最高次数与最低次数：当所有数同时缩小为 1/2 时，哪一边缩得更快？",
            "如果全相等和单边角都混过去了，试一试“两两相等、其余取 0”或整体取 1/2。",
            f"代入 （{'，'.join(a['point'])}），左边等于 {s['lhs_value']}，右边等于 {s['rhs_value']}，原式不成立。",
        ]
    if s["kind"] == "strict_gap":
        return [
            "先把原式拆成两段熟悉的非负块，看看每一段单独在什么数字下能等于 0。",
            "第一段想取 0 所需的数字，和第二段想取 0 所需的数字，能同时满足吗？",
            "既然两边抢同一个未知数、没法同时取 0，直接把已知和式代进去消掉一个字母。",
            "对剩下的单字母式子配方，把平方项提出来，看看底下真正垫着多大的正数。",
            f"配方后左减右恒等于平方和外加正余量 {s['gap']}，永远取不到右边那个下界。",
        ]
    return [
        "先代全相等的数字或题目约束允许的简单整数，看看左右两边能不能刚好相等。",
        "记下让左右相等的那组数字——如果能配成平方和，每一个平方括号在那组数字处都必须恰好等于 0！",
        "围绕这组使等号成立的差值（例如两数之差或某数减常数）去凑平方项。",
        "若有已知总和条件，先把总和乘上合适倍数垫进式子，再合并剩余项。",
        f"核对平方和拆解（共 {s['term_count']} 项），在 （{'，'.join(a.get('equality_point') or [])}） 处左右恰好相等。",
    ]


def review(pair):
    from .lessons import review as build
    return build(pair)
