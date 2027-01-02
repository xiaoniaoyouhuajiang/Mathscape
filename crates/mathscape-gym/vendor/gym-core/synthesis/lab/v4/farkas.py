"""Exact rational Farkas / LP duality over Q (Quant no-arbitrage & network flow-cut)."""
from collections import deque
from dataclasses import dataclass
from fractions import Fraction as Q

from ...domains.observation import dot, rational, wire
from ...experiment import encode
from ..core import Reject, fields, need, number

TASK = "duality_farkas/v1"
GRAMMAR = {
    "meaning": "Exact rational Farkas/LP duality over Q. "
               "skin='arbitrage': payoffs D (m x S) and prices p (len m); "
               "submit strictly positive state-price vector q>0 with D*q=p (op='measure'), "
               "or arbitrage portfolio w with D^T*w>=0, p^T*w<=0 and strict gain (op='arbitrage'). "
               "skin='flow': directed network on 0..n-1 from source to sink, edges [u,v,cap], target>0; "
               "submit feasible flow f with 0<=f_e<=cap_e, conservation and net outflow>=target (op='flow'), "
               "or s-t cut vertex set S (source in S, sink not in S) with forward capacity<target (op='cut').",
    "actions": [
        {"op": "measure", "q": "vector"},
        {"op": "arbitrage", "w": "vector"},
        {"op": "flow", "f": "vector"},
        {"op": "cut", "S": "int_list"},
    ],
}


def exact(value):
    try:
        return rational(value)
    except ValueError as exc:
        raise Reject("invalid_number") from exc


def vec(xs, n, read=number):
    need(type(xs) is list and len(xs) == n, "invalid_vector")
    return tuple(read(v) for v in xs)


@dataclass(frozen=True)
class ArbitrageProblem:
    skin: str
    payoffs: tuple
    prices: tuple

    def public(self):
        return {
            "task": TASK,
            "field": "Q",
            "skin": "arbitrage",
            "payoffs": [wire(r) for r in self.payoffs],
            "prices": wire(self.prices),
        }


@dataclass(frozen=True)
class FlowProblem:
    skin: str
    n: int
    source: int
    sink: int
    edges: tuple
    target: Q

    def public(self):
        return {
            "task": TASK,
            "field": "Q",
            "skin": "flow",
            "n": self.n,
            "source": self.source,
            "sink": self.sink,
            "edges": [[u, v, str(c)] for u, v, c in self.edges],
            "target": str(self.target),
        }


def parse(obj):
    need(type(obj) is dict, "invalid_problem")
    skin = obj.get("skin")
    if skin == "arbitrage":
        fields(obj, "task", "field", "skin", "payoffs", "prices")
        need(obj["task"] == TASK and obj["field"] == "Q", "invalid_problem")
        raw_d, raw_p = obj["payoffs"], obj["prices"]
        need(type(raw_d) is list and 1 <= len(raw_d) <= 8, "invalid_dimensions")
        m = len(raw_d)
        need(type(raw_d[0]) is list and 1 <= len(raw_d[0]) <= 8, "invalid_dimensions")
        s = len(raw_d[0])
        D = tuple(vec(row, s) for row in raw_d)
        p = vec(raw_p, m)
        return ArbitrageProblem("arbitrage", D, p)
    if skin == "flow":
        fields(obj, "task", "field", "skin", "n", "source", "sink", "edges", "target")
        need(obj["task"] == TASK and obj["field"] == "Q", "invalid_problem")
        n, src, dst = obj["n"], obj["source"], obj["sink"]
        need(type(n) is int and 2 <= n <= 12, "invalid_dimensions")
        need(type(src) is int and type(dst) is int and 0 <= src < n and 0 <= dst < n and src != dst,
             "invalid_terminals")
        raw_edges = obj["edges"]
        need(type(raw_edges) is list and 1 <= len(raw_edges) <= 32, "invalid_edges")
        edges, seen = [], set()
        for item in raw_edges:
            need(type(item) is list and len(item) == 3, "invalid_edges")
            u, v, cap_raw = item
            need(type(u) is int and type(v) is int and 0 <= u < n and 0 <= v < n and u != v,
                 "invalid_edges")
            need((u, v) not in seen, "duplicate_edge")
            seen.add((u, v))
            cap = number(cap_raw)
            need(cap >= 0, "negative_capacity")
            edges.append((u, v, cap))
        target = number(obj["target"])
        need(target > 0, "invalid_target")
        return FlowProblem("flow", n, src, dst, tuple(edges), target)
    raise Reject("invalid_problem")


def _decode(p, action):
    need(type(action) is dict, "invalid_action")
    op = action.get("op")
    if p.skin == "arbitrage":
        need(op in ("measure", "arbitrage"), "wrong_skin_action")
        if op == "measure":
            fields(action, "op", "q")
            return op, vec(action["q"], len(p.payoffs[0]))
        fields(action, "op", "w")
        return op, vec(action["w"], len(p.prices))
    need(op in ("flow", "cut"), "wrong_skin_action")
    if op == "flow":
        fields(action, "op", "f")
        return op, vec(action["f"], len(p.edges))
    fields(action, "op", "S")
    raw = action["S"]
    need(type(raw) is list and 1 <= len(raw) < p.n, "invalid_cut")
    need(all(type(v) is int and 0 <= v < p.n for v in raw) and len(set(raw)) == len(raw),
         "invalid_cut")
    return op, tuple(raw)


def _flow_divergences(p, f):
    div = [Q(0)] * p.n
    for x, (u, v, _) in zip(f, p.edges):
        div[u] += x
        div[v] -= x
    return tuple(div)


def _farkas_arbitrage(p, w):
    state_gains = tuple(dot(col, w) for col in zip(*p.payoffs))
    cost = dot(p.prices, w)
    w_pos = tuple(max(x, Q(0)) for x in w)
    w_neg = tuple(max(-x, Q(0)) for x in w)
    return {
        "kind": "arbitrage",
        "cost": str(cost),
        "state_payoffs": wire(state_gains),
        "farkas": {
            "lp_form": "D*q<=p, -D*q<=-p, -I*q<0",
            "y_upper": wire(w_pos),
            "y_lower": wire(w_neg),
            "y_strict_pos": wire(state_gains),
            "rhs_value": str(cost),
        },
    }


def _farkas_cut(p, s_nodes):
    s_set = set(s_nodes)
    crossing = [idx for idx, (u, v, _) in enumerate(p.edges) if u in s_set and v not in s_set]
    cap_sum = sum((p.edges[idx][2] for idx in crossing), Q(0))
    y_node = [Q(int(v in s_set)) for v in range(p.n)]
    y_cap = [Q(int(u in s_set and v not in s_set)) for u, v, _ in p.edges]
    y_low = [Q(int(u not in s_set and v in s_set)) for u, v, _ in p.edges]
    return {
        "kind": "cut_blocked",
        "cut": list(s_nodes),
        "crossing_edges": crossing,
        "cut_capacity": str(cap_sum),
        "deficit": str(p.target - cap_sum),
        "farkas": {
            "lp_form": "f<=cap, -f<=0, -div_s<=-target, div_internal=0",
            "y_node": wire(y_node),
            "y_cap": wire(y_cap),
            "y_low": wire(y_low),
            "rhs_value": str(cap_sum - p.target),
        },
    }


def construct(p, action):
    op, val = _decode(p, action)
    if op == "measure":
        priced = tuple(dot(row, val) for row in p.payoffs)
        total = sum(val, Q(0))
        probs = tuple(x / total for x in val) if total > 0 else val
        src = {
            "kind": "no_arbitrage",
            "priced": wire(priced),
            "normalized_measure": wire(probs),
            "discount_sum": str(total),
            "farkas": {
                "dual_alternative": "p^T*w = q^T*(D^T*w) > 0 whenever D^T*w >= 0 and D^T*w != 0",
                "min_state_price": str(min(val)),
            },
        }
    elif op == "arbitrage":
        src = _farkas_arbitrage(p, val)
    elif op == "flow":
        div = _flow_divergences(p, val)
        src = {
            "kind": "feasible_flow",
            "net_outflow": str(div[p.source]),
            "divergences": wire(div),
            "slacks": wire(c - x for x, (_, _, c) in zip(val, p.edges)),
            "farkas": {
                "dual_alternative": "for every s-t cut S, cut_capacity(S) >= net_outflow >= target",
                "margin": str(div[p.source] - p.target),
            },
        }
    else:
        src = _farkas_cut(p, val)
    return {"source": src}


def verify(p, action, proof):
    """Pure Fraction dual-return verification; never calls LP or max-flow solvers."""
    need(type(proof) is dict, "invalid_proof")
    fields(proof, "source")
    src = proof["source"]
    need(type(src) is dict, "invalid_proof")
    op, val = _decode(p, action)

    if op == "measure":
        need(all(x > 0 for x in val), "not_positive_measure")
        priced = tuple(dot(row, val) for row in p.payoffs)
        need(priced == p.prices, "pricing_mismatch")
        expected = construct(p, action)["source"]
    elif op == "arbitrage":
        gains = tuple(dot(col, val) for col in zip(*p.payoffs))
        cost = dot(p.prices, val)
        need(min(gains) >= 0, "negative_state_payoff")
        need(cost <= 0, "positive_cost")
        need(cost < 0 or max(gains) > 0, "trivial_portfolio")
        fk = src.get("farkas")
        need(type(fk) is dict, "invalid_farkas")
        y_up = vec(fk.get("y_upper"), len(p.prices), exact)
        y_lo = vec(fk.get("y_lower"), len(p.prices), exact)
        y_st = vec(fk.get("y_strict_pos"), len(p.payoffs[0]), exact)
        need(all(x >= 0 for x in (*y_up, *y_lo, *y_st)), "farkas_sign")
        # Independently check y^T A_lp == 0 on every state column s:
        for s_idx, col in enumerate(zip(*p.payoffs)):
            lhs_col = dot(col, y_up) - dot(col, y_lo) - y_st[s_idx]
            need(lhs_col == 0, "farkas_balance")
        rhs_val = dot(p.prices, y_up) - dot(p.prices, y_lo)
        need(rhs_val <= 0 and (rhs_val < 0 or any(x > 0 for x in y_st)), "farkas_bound")
        expected = _farkas_arbitrage(p, val)
    elif op == "flow":
        for x, (_, _, cap) in zip(val, p.edges):
            need(0 <= x <= cap, "capacity_violation")
        div = _flow_divergences(p, val)
        for v in range(p.n):
            if v not in (p.source, p.sink):
                need(div[v] == 0, "conservation_violation")
        need(div[p.source] == -div[p.sink] and div[p.source] >= p.target, "flow_below_target")
        expected = construct(p, action)["source"]
    else:
        s_set = set(val)
        need(p.source in s_set and p.sink not in s_set, "not_st_cut")
        fk = src.get("farkas")
        need(type(fk) is dict, "invalid_farkas")
        y_node = vec(fk.get("y_node"), p.n, exact)
        y_cap = vec(fk.get("y_cap"), len(p.edges), exact)
        y_low = vec(fk.get("y_low"), len(p.edges), exact)
        need(all(x >= 0 for x in (*y_cap, *y_low)) and y_node[p.source] == 1 and y_node[p.sink] == 0,
             "farkas_sign")
        # Independently check y^T A_lp == 0 on every edge flow variable f_e:
        for idx, (u, v, _) in enumerate(p.edges):
            need(y_cap[idx] - y_low[idx] - (y_node[u] - y_node[v]) == 0, "farkas_balance")
        rhs_val = sum((y_cap[idx] * cap for idx, (_, _, cap) in enumerate(p.edges)), Q(0)) - p.target
        need(rhs_val < 0, "cut_not_blocking")
        expected = _farkas_cut(p, val)

    need(encode(proof) == encode({"source": expected}), "proof_mismatch")


def _simplex_arbitrage(D, p):
    """Exact rational Bland's-rule Simplex on the always-feasible, always-bounded FTAP LP.

    Maximize (D*1 - p)^T w subject to:
      -D^T w <= 0,  p^T w <= 0,  (D*1 - p)^T w <= 1.
    Returns ('arbitrage', w) if max == 1, else ('measure', q) from exact optimal duals!
    """
    m, S = len(p), len(D[0])
    c0 = [sum(D[i][s] for s in range(S)) - p[i] for i in range(m)]
    # Rows of M0 (len S + 2, width m):
    M0 = [[-D[i][s] for i in range(m)] for s in range(S)]
    M0.append(list(p))
    M0.append(list(c0))
    num_rows = S + 2
    num_vars = 2 * m  # w = w_pos - w_neg
    total_cols = num_vars + num_rows

    # Build tableau: num_rows constraint rows + 1 objective row (row[-1] is RHS).
    tab = []
    for r in range(num_rows):
        row = [Q(M0[r][i]) for i in range(m)] + [Q(-M0[r][i]) for i in range(m)]
        row += [Q(int(r == k)) for k in range(num_rows)]
        row.append(Q(1 if r == num_rows - 1 else 0))
        tab.append(row)
    # Objective row stores reduced costs c_j - z_j (maximize):
    obj = [Q(c0[i]) for i in range(m)] + [Q(-c0[i]) for i in range(m)] + [Q(0)] * (num_rows + 1)
    tab.append(obj)
    basis_cols = [num_vars + r for r in range(num_rows)]

    while True:
        # Bland's rule: smallest column index with positive reduced cost.
        enter = next((j for j in range(total_cols) if tab[-1][j] > 0), None)
        if enter is None:
            break
        leave = None
        best_ratio = None
        for r in range(num_rows):
            a_re = tab[r][enter]
            if a_re > 0:
                ratio = tab[r][-1] / a_re
                key = (ratio, basis_cols[r])
                if best_ratio is None or key < best_ratio:
                    best_ratio = key
                    leave = r
        need(leave is not None, "unbounded_ftap_lp")
        piv = tab[leave][enter]
        tab[leave] = [v / piv for v in tab[leave]]
        for r in range(num_rows + 1):
            if r != leave and tab[r][enter] != 0:
                factor = tab[r][enter]
                tab[r] = [a - factor * b for a, b in zip(tab[r], tab[leave])]
        basis_cols[leave] = enter

    opt_val = -tab[-1][-1]
    if opt_val > 0:
        vals = [Q(0)] * total_cols
        for r, col in enumerate(basis_cols):
            vals[col] = tab[r][-1]
        w = [vals[i] - vals[m + i] for i in range(m)]
        # Clear denominators by positive LCM so portfolio weights are clean integers!
        from math import gcd, lcm
        den = lcm(*(x.denominator for x in w))
        ints = [int(x * den) for x in w]
        g = 0
        for v in ints:
            g = gcd(g, abs(v))
        if g > 1:
            ints = [v // g for v in ints]
        return {"op": "arbitrage", "w": [str(v) for v in ints]}

    # opt_val == 0: extract exact dual multipliers y = -obj[slack_cols] >= 0!
    y = [-tab[-1][num_vars + r] for r in range(num_rows)]
    q_tilde = y[:S]
    lam = y[S]
    q_star = [(q_tilde[s] + Q(1)) / (lam + Q(1)) for s in range(S)]
    return {"op": "measure", "q": wire(q_star)}


def _edmonds_karp(p):
    """Exact rational Edmonds-Karp max-flow & residual min-cut extraction."""
    E = len(p.edges)
    flow = [Q(0)] * E
    adj = [[] for _ in range(p.n)]
    for idx, (u, v, _) in enumerate(p.edges):
        adj[u].append((v, idx, 1))
        adj[v].append((u, idx, -1))

    while True:
        parent = {p.source: None}
        q = deque([p.source])
        while q and p.sink not in parent:
            u = q.popleft()
            for v, idx, sign in adj[u]:
                if v in parent:
                    continue
                cap = p.edges[idx][2]
                res = (cap - flow[idx]) if sign == 1 else flow[idx]
                if res > 0:
                    parent[v] = (u, idx, sign, res)
                    q.append(v)
        if p.sink not in parent:
            break
        aug = None
        cur = p.sink
        while parent[cur] is not None:
            u, idx, sign, res = parent[cur]
            aug = res if aug is None or res < aug else aug
            cur = u
        cur = p.sink
        while parent[cur] is not None:
            u, idx, sign, _ = parent[cur]
            flow[idx] += aug * sign
            cur = u

    total = sum((flow[idx] for idx, (u, _, _) in enumerate(p.edges) if u == p.source), Q(0)) - \
            sum((flow[idx] for idx, (_, v, _) in enumerate(p.edges) if v == p.source), Q(0))
    if total >= p.target:
        return {"op": "flow", "f": wire(flow)}
    # Reachable set in residual network is a minimum s-t cut of capacity == total < target!
    seen = {p.source}
    q = deque([p.source])
    while q:
        u = q.popleft()
        for v, idx, sign in adj[u]:
            if v in seen:
                continue
            res = (p.edges[idx][2] - flow[idx]) if sign == 1 else flow[idx]
            if res > 0:
                seen.add(v)
                q.append(v)
    return {"op": "cut", "S": sorted(seen)}


def actions(p):
    if p.skin == "arbitrage":
        yield _simplex_arbitrage(p.payoffs, p.prices)
    else:
        yield _edmonds_karp(p)


def statement(p):
    if p.skin == "arbitrage":
        S = len(p.payoffs[0])
        header = f"明天只会出现 {S} 种结果之一。今天有 {len(p.prices)} 份合约，按份数自由买卖（允许卖空或拆成有理数份）："
        lines = [header, ""]
        for i, (row, pr) in enumerate(zip(p.payoffs, p.prices), 1):
            lines.append(f"{i}. 今天报价 {pr}，明天在各结果下依次兑付 （{'，'.join(wire(row))}）")
        lines.append("")
        lines.append("能否给每种结果配一个严格为正的折算权重，使每份合约今天的报价恰好等于明天兑付的加权和？"
                     "若不能，请配出一组买卖份数，使今天净支出不超过 0，明天任何结果下都不亏，且至少一处净赚。")
        return "\n".join(lines)
    lines = [
        f"管网共有 {p.n} 个节点（编号 0 到 {p.n - 1}），要把货物从起点 {p.source} 送到终点 {p.sink}。"
        "每条单向管道标明了最大通行量：",
        "",
    ]
    for i, (u, v, cap) in enumerate(p.edges, 1):
        lines.append(f"{i}. {u} → {v}（上限 {cap}）")
    lines.append("")
    lines.append(f"中间节点不囤货也不凭空产货。能否同时送出至少 {p.target} 的总货量？"
                 "若能，写出每条管道的输送量；若不能，划出一道把起点和终点隔开的边界，证明正向跨过边界的管道上限总和不够。")
    return "\n".join(lines)


def hints(p, record):
    a, s = record["action"], record["proof"]["source"]
    if p.skin == "arbitrage":
        if a["op"] == "measure":
            return [
                "先看前两份合约对各结果的权重之和与差有什么硬约束。",
                "把每个结果的权重都设成未知正数，逐份合约对齐今天的报价。",
                "注意每个结果的权重都必须严格大于 0，不能把某种可能彻底当成 0。",
                "先定下极端结果的权重，再看中间结果还剩多少正余量。",
                f"核对这组严格为正的结果权重：（{'，'.join(a['q'])}）。",
            ]
        return [
            "如果觉得某份合约报价偏低或偏高，试着用其余合约拼出和它相近的明日兑付。",
            "让拼出来的组合在大多数结果下刚好相抵为零，只留下一两个结果净赚。",
            "卖出偏贵的那一边、买进偏便宜的那一边，算一算今天总共要掏多少钱。",
            "检查所有可能结果：有没有哪一种结果会倒贴钱？",
            f"按份数 （{'，'.join(a['w'])}） 组合，今天净支出 {s['cost']}，明日各结果兑付 （{'，'.join(s['state_payoffs'])}）。",
        ]
    if a["op"] == "flow":
        return [
            f"先算起点 {p.source} 发出的所有管道上限总和，以及终点 {p.sink} 收到的管道上限总和。",
            "如果某一边直接通往终点的管道不够宽，能不能借中间连接管把多余货量转过去？",
            "在每个中间节点核对：流进来的总量必须恰好等于流出去的总量。",
            "逐条管道检查输送量有没有超过各自上限或变成负数。",
            f"依次按 （{'，'.join(a['f'])}） 输送，起点净送出 {s['net_outflow']}。",
        ]
    return [
        f"起点发出的上限总和与终点收到的上限总和虽然不少于 {p.target}，但中间转运够不够宽？",
        "试着画一条分界线，把起点留在圈内、终点留在圈外。",
        "凡是从起点运到终点的货，途中至少要从圈内跨到圈外一次。",
        "把所有从圈内指向圈外的管道上限加起来（圈外指回圈内的不算正向送出）。",
        f"把节点 {a['S']} 划在圈内，正向跨界管道上限总和只有 {s['cut_capacity']}，严格小于 {p.target}。",
    ]


def review(pair):
    from .lessons import review as build
    return build(pair)
