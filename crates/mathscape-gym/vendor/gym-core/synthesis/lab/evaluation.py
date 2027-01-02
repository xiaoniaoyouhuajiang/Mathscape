"""Paired evaluation separate from the one-operation teaching filter."""
from collections import Counter
from random import Random
from pathlib import Path

from ..discovery.transport import candidates, columns, apply_rows
from ..domains.observation import Problem, dot
from ..domains.solver import solve
from ..domains.verifier import verify as verify_reference
from ..experiment import digest, encode
from . import affine
from .core import inspect, need, strict_json
from .proposer import Replay, collect, judge, request
from .quality import OBS, SEED, choose, random_row

K = 3
FIXTURE = Path(__file__).with_name("fixtures") / "proposals.json"


def cases():
    # No search-success, label or candidate filter. Require two initially dense
    # rows: each elementary operation changes only one row, so one cannot suffice.
    rng = Random(83579)
    for i in range(18):
        n = 4+i%2
        while True:
            A = [random_row(rng,n,3) for _ in range(2)]
            A += [random_row(rng,n,2) for _ in range(n-2)]
            if len(set(A)) == n and all(map(any, zip(*A))):
                break
        x = [rng.randint(-4,6) for _ in range(n)]
        c = [int(j == i%n) for j in range(n)]
        yield Problem(A,[dot(row,x) for row in A],c).public()
    for a,b in [(1,3), (2,-7), (-2,3), (3,5), (1,-4), (-3,4)]:
        yield affine.Orbit(2,2*a,2*b,1,9).public()


def pool(q):
    d,p = inspect(q)
    if d.TASK == OBS:
        # Both deterministic orderings see the same public two-step pool.
        dense = sum(len(columns(r))>2 for r in p.A)
        return [{"op":"rows","steps":ops}
                for _,ops in candidates(p.A,depth=2,limit=128)
                if len(ops)==2 or (ops and dense==1)]
    return list(d.actions(p))


def synthetic(payload):
    """Deterministic fixture author, NOT model output. No labels or engine proofs."""
    q = payload["public"]
    k = payload["grammar"]["top_k"]
    d,p = inspect(q)
    if d.TASK == OBS:
        def priority(action):
            A = p.A
            for op in action["steps"]:
                A = apply_rows(A,op)
            return sum(max(0,len(columns(row))-2) for row in A)
        actions = sorted(pool(q),key=priority)
    else:
        # Deliberately limited proposer: only guesses integer origins in [-4,4].
        guesses = sorted(range(-4,5), key=lambda t: abs((p.L-p.M)*t-p.B))
        actions = [{"op":"translate","value":t} for t in guesses]
        if p.M == p.L:
            actions.insert(0, {"op":"drift","value":str(p.b)})
    return encode({"candidates":actions[:k]})


def fixture():
    # Recording is separate from replay. Only the public JSON reaches synthetic().
    batches,_ = choose(SEED)
    exercises = [q for batch in batches.values() for pair in batch for q in pair.questions]
    records = {}
    for q in [*cases(), *exercises]:
        req = request(q,K)
        records[digest(encode(req))] = synthetic(req)
    return {"origin":"synthetic_public_heuristic", "k":K, "responses":records}


def replay_client():
    data = strict_json(FIXTURE.read_bytes())
    need(data["origin"]=="synthetic_public_heuristic" and data["k"]==K, "wrong_fixture")
    return Replay(data["responses"])


def success(trials):
    return any(t["status"]=="accepted" for t in trials)


def metrics(rows):
    total = len(rows)
    errors = Counter(r["request_error"] for r in rows if r["request_error"])
    rejected = Counter(t for r in rows for t in r["proposed"] if t!="accepted")
    result = {"problems":total, "request_errors":dict(errors),
              "rejections":dict(rejected),
              "fallback_calls":sum(r["fallback"] for r in rows),
              "assisted_trials":sum(len(r["proposed"])+r["fallback_trials"] for r in rows)}
    for label in ("baseline","proposed","matched"):
        n = sum("accepted" in r[label] for r in rows)
        result[label] = {"solved":n, "coverage":round(n/total,4),
                         "top1":sum(r[label][:1]==["accepted"] for r in rows),
                         "trials":sum(len(r[label]) for r in rows),
                         "accepted_candidates":sum(r[label].count("accepted") for r in rows)}
    result["assisted_solved"] = sum(r["solved"] for r in rows)
    result["assisted_coverage"] = round(result["assisted_solved"]/total,4)
    return result


def evaluate(client, origin):
    rows = []
    for i,q in enumerate(cases(),1):
        deterministic = pool(q)
        base = [judge(q,a) for a in deterministic[:K]]
        response = collect(client,q,K)
        proposed = response["trials"]
        # Same-slot counterfactual: reserve one of K slots for the deterministic
        # order. Reuse adjudications; this is not an additional model call.
        matched = proposed[:K-1]
        if not success(matched):
            matched = matched + base[:K-len(matched)]
        # Backstop uses the same deterministic order as the baseline. Charge
        # it separately; do not count fallback wins as proposer successes.
        fallback = not success(proposed)
        used = base if fallback else []
        truth = None
        if q["task"] == OBS:
            p = Problem.parse(q)
            truth = solve(p)
            verify_reference(p,truth)
        for t in base+proposed:
            if t["status"]=="accepted" and truth:
                need(t["record"]["proof"]["source"]["kind"]==truth["kind"],
                     "reference_disagreement")
        rows.append({"case":i,"task":q["task"],"request_sha256":digest(encode(request(q,K))),
                     "pool_size":len(deterministic),
                     "baseline":[t["status"] for t in base],
                     "proposed":[t["status"] for t in proposed],
                     "matched":[t["status"] for t in matched],
                     "request_error":response["request_error"],
                     "fallback":fallback,"fallback_trials":len(used),
                     "solved":success(used+proposed)})
    group = {"all":rows, "observation":[r for r in rows if r["task"]==OBS],
             "affine":[r for r in rows if r["task"]==affine.TASK]}
    return {"origin":origin,"top_k":K,"cases":rows,
            "metrics":{name:metrics(items) for name,items in group.items()}}
