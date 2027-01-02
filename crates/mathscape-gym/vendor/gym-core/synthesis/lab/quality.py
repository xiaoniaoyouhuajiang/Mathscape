"""Sample before solving. The ranking is a teaching hypothesis, not a difficulty label."""
from collections import Counter
from fractions import Fraction as Q
from itertools import permutations
from random import Random

from ..domains.observation import Problem, dot
from ..domains.solver import solve
from ..domains.verifier import verify
from ..discovery.search import Budget, search
from ..discovery.transport import candidates, columns, transport
from ..experiment import digest, encode
from . import affine, observation
from .core import Pair, Reject, blind, need, prove

SEED = 20270102
OBS = observation.TASK
REC = affine.TASK


def random_row(rng, n, width):
    row = [0]*n
    for i in rng.sample(range(n), width):
        row[i] = rng.choice([1, 1, 1, -1, -1, 2] if width > 2 else [1, 1, 1, -1])
    return tuple(row)


def sample_linear(rng, n):
    # Independent draws of the common rows, replacements, query and state.
    # No reference graph, inverse row operation or hand-set flip.
    common = [random_row(rng, n, rng.choice([2,2,2,3])) for _ in range(n-1)]
    options = [random_row(rng, n, 2) for _ in range(2)]
    target = rng.randrange(n)
    c = tuple(int(k == target) for k in range(n))
    scale = rng.choice([1]*12 + [2])
    x = [Q(rng.randint(-3,6), scale) for _ in range(n)]
    return tuple(Problem(common+[r], [dot(row,x) for row in common+[r]], c)
                 for r in options)


def sample_affine(rng):
    L = rng.choice([1,1,2,3])
    a = rng.choice([-3,-2,-1,0,1,2,3])
    b = rng.randint(-6,6)
    x = rng.randint(-5,6)
    N = rng.randint(4,12)
    return tuple(affine.Orbit(L, L*v, b*L, x, N) for v in (a,1))


def classify(p):
    cert = solve(p)
    verify(p, cert)
    return cert["kind"]


def shape(p):
    # Isomorphism key up to renaming, common row order and swapping twins.
    def row(r, perm):
        v = tuple(int(r[i]) for i in perm)
        return min(v, tuple(-a for a in v))
    a,b = p
    return encode(min((row(a.c, perm), sorted(row(r,perm) for r in a.A[:-1]),
                       sorted(row(r,perm) for r in [a.A[-1],b.A[-1]]))
                      for perm in permutations(range(len(a.c)))))


def tree(rows, n):
    if any(len(columns(r)) != 2 or max(map(abs, r)) != 1 for r in rows):
        return False
    reached = {0}
    for _ in range(n-1):
        for r in rows:
            if reached.intersection(columns(r)):
                reached.update(columns(r))
    return len(reached) == n


def metrics(peak, coefficient, ratio, changes):
    need(changes == 1, "contrast")
    need(ratio >= 2, "low_compression")
    clean = 1 if peak <= 12 and coefficient <= 2 else 0.8
    return {"peak": int(peak), "max_coefficient": int(coefficient),
            "cleanliness": clean, "compression": round(float(ratio), 3),
            "changed_conditions": changes, "contrast": 1,
            "score": round(30*clean + 4*min(float(ratio),10) + 30, 2)}


def primary_edges_distinct(a,b):
    common = {tuple(columns(r)) for r in a.A[:-1] if len(columns(r)) == 2}
    return all(tuple(columns(p.A[-1])) not in common for p in (a,b))


def linear_pair(a,b):
    n = len(a.c)
    need(4 <= n <= 5 and all(len(p.A)==n for p in (a,b)), "size")
    nums = [v for p in (a,b) for row in (*p.A, p.y, p.c) for v in row]
    need(all(v.denominator == 1 for v in nums), "fraction")
    peak = max(abs(v) for p in (a,b) for v in p.y)
    coef = max(abs(v) for p in (a,b) for row in (*p.A,p.c) for v in row)
    need(peak <= 24 and coef <= 2, "large_numbers")
    changes = sum((r,u) != (s,v) for r,u,s,v in zip(a.A,a.y,b.A,b.y,strict=True))
    need(a.c == b.c and len(columns(a.c)) == 1 and max(a.c)==1 and
         a.A[:-1] == b.A[:-1] and a.y[:-1] == b.y[:-1] and a.A[-1] != b.A[-1],
         "contrast")
    # Common T: no action on the replaced row. Prefer integer graph edges.
    dense = [i for i,r in enumerate(a.A[:-1]) if len(columns(r)) > 2]
    need(len(dense) == 1, "not_one_T")
    need(all(len(columns(p.A[-1])) == 2 and max(map(abs,p.A[-1])) == 1
             for p in (a,b)), "edge_complexity")
    need(primary_edges_distinct(a,b), "repeated_edge")
    viable = []
    for rows, ops in candidates(a.A[:-1], 1, 32):
        if (ops and tree(rows,n) and all(columns(p.A[-1]) not in list(map(columns,rows)) for p in (a,b))
                and abs(Q(ops[0][2])) <= 2 and Q(ops[0][2]).denominator == 1):
            viable.append(ops)
    need(viable, "no_simple_graph")
    ka, kb = classify(a), classify(b)
    need({ka,kb} == {"ambiguous","recoverable"}, "no_flip")
    if ka == "ambiguous":
        a,b = b,a
    attempts = []
    for p in (a,b):
        direct = search(p, Budget(support=3, trials=64, states=0))
        need(direct["status"] == "unknown", "direct_shortcut")
        attempts.append(len(direct["trials"]))
    ops = min(viable, key=lambda z: (abs(Q(z[0][2])), z))
    action = {"op":"rows","steps":ops}
    questions = (a.public(), b.public())
    records = tuple(prove(q, action) for q in questions)
    # Require the changed edge to be visible in the perturbation of the other problem.
    h = tuple(map(Q,records[1]["proof"]["X"]["vector"]))
    need(dot(a.A[-1],h) != 0 and dot(b.A[-1],h) == 0, "contrast")
    dest, _ = transport(a,ops)
    need(max(map(abs,dest.y)) <= 24, "large_numbers")
    # Trial counts are intentionally capped and not wall time.
    m = metrics(max(peak,max(map(abs,dest.y))), coef, Q(min(attempts),1+n), changes)
    m.update(direct_trials=attempts, local_units=1+n, t_steps=1)
    return Pair(questions, records, m, shape((a,b)))


def affine_pair(p,q):
    need(p.L == q.L and p.M != q.M and (p.B,p.initial,p.N) == (q.B,q.initial,q.N)
         and q.M == q.L, "contrast")
    need(p.B and p.a not in (0,1,-1), "degenerate")
    fixed = p.b/(1-p.a)
    need(fixed.denominator == p.a.denominator == p.b.denominator == 1, "fraction")
    need(p.initial != fixed, "stationary")
    peak = max(abs(p.initial), abs(p.B), abs(fixed), abs(p.initial-fixed))
    coef = max(p.L, abs(p.M))
    need(peak <= 12 and coef <= 6 and abs(fixed) <= 5, "large_numbers")
    public = (p.public(),q.public())
    records = tuple(blind(v) for v in public)
    results = [r["proof"]["source"] for r in records]
    need([r["fixed_point_exists"] for r in results] == [True,False], "no_flip")
    need(all(abs(Q(r["value"])) <= 30000 for r in results), "large_answer")
    changes = sum(getattr(p,k)!=getattr(q,k) for k in vars(p))
    m = metrics(peak,coef,Q(p.N,3),changes)
    m.update(direct_updates=p.N, local_units=3, t_steps=1)
    return Pair(public,records,m,encode([int(p.a), int(p.b)]))


def select(seed, observations=5000, recurrences=180):
    rng = Random(seed)
    groups = {}
    stats = {}
    for label, count in (("observation",observations), ("affine",recurrences)):
        reasons, valid = Counter(), {}
        for i in range(count):
            try:
                pair = (linear_pair(*sample_linear(rng,4+i%2)) if label=="observation"
                        else affine_pair(*sample_affine(rng)))
            except Reject as exc:
                reasons[str(exc)] += 1
                continue
            key = pair.structure
            if key not in valid or pair.metrics["score"] > valid[key].metrics["score"]:
                valid[key] = pair
        ranked = sorted(valid.values(),key=lambda z: (-z.metrics["score"],digest(z.structure)))
        groups[label] = ranked
        stats[label] = {"sampled":count, "first_rejection":dict(reasons),
                        "passed":count-sum(reasons.values()), "distinct":len(ranked)}
    return groups, stats


def choose(seed):
    for count in (5000, 10000, 20000):
        groups, stats = select(seed, count)
        pairs = {}
        for split,n in (("practice",4), ("holdout",5)):
            obs = [p for p in groups["observation"] if len(p.questions[0]["c"])==n]
            rec = [p for p in groups["affine"] if (p.questions[0]["M"] > 0)==(n==4)]
            if split == "holdout":
                rec.sort(key=lambda p: p.questions[0]["L"] == 1)
            pairs[split] = obs[:2] + rec[:1]
        if all(len(batch)==3 for batch in pairs.values()):
            break
    else:
        raise ValueError("insufficient distinct pairs, try another seed")
    for key, n in (("observation",4), ("affine",2)):
        stats[key]["selected"] = n
    return pairs, stats
