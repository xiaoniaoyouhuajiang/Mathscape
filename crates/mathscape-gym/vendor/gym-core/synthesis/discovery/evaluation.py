"""Fixed-budget comparisons. The unrestricted baseline is never a fallback."""
from collections import Counter
from dataclasses import asdict
from pathlib import Path
import json

from ..domains.observation import Problem
from ..domains.pairs import graphs, sample
from ..domains.solver import solve
from ..domains.verifier import verify
from .packet import DEFAULT_SEED, SPLITS, build, replay
from .search import Budget, search, validate_route


CONFIGS = {
    "direct_support_3": Budget(states=0),
    "direct_support_4": Budget(support=4, states=0),
    "local_without_mixing": Budget(trials=0, depth=0),
    "local_with_mixing": Budget(trials=0),
    "combined": Budget(),
}


def baseline(p):
    cert = solve(p)
    verify(p, cert)
    return cert["kind"]


def score(problems, budget):
    stats = Counter({"checked": 0, "unknown": 0, "attempts": 0})
    for p, expected in problems:
        r = search(p, budget)
        stats["attempts"] += len(r["trials"]) + len(r["transports"])
        if r["status"] == "unknown":
            stats["unknown"] += 1
            continue
        if r["status"] != expected:
            raise ArithmeticError("disagrees with independent elimination")
        for entry in r["routes"]:
            validate_route(p, entry)
        stats["checked"] += 1
        stats[r["status"]] += 1
    return dict(stats)


def benchmark(seed=DEFAULT_SEED):
    pair_cases = [p for edges in graphs() for p, _ in sample(seed, edges)]
    files, _ = build(seed)
    generated = [Problem.parse(json.loads(body)) for path, body in files.items()
                 if path.startswith("reader/") and path.endswith(".json")]
    report = {"seed": seed, "budgets": {k: asdict(v) for k, v in CONFIGS.items()}}
    for name, tasks in [("pairs", pair_cases), ("reverse", generated)]:
        labelled = [(p, baseline(p)) for p in tasks]
        report[name] = {k: score(labelled, budget) for k, budget in CONFIGS.items()}
    return report


def sage_check(folder: Path):
    replay(folder)
    try:
        import sage.all as sg
    except ImportError as exc:
        raise RuntimeError("use sage -python for this command") from exc
    totals = Counter()
    for sizes in SPLITS.values():
        for n in sizes:
            data = json.loads((folder / f"teacher/{n}.json").read_bytes())
            for q in data["questions"]:
                obj = q["public"]
                A = sg.matrix(sg.QQ, obj["A"])
                y = sg.vector(sg.QQ, obj["y"])
                c = sg.vector(sg.QQ, obj["c"])
                if A.augment(y.column()).rank() != A.rank():
                    raise ValueError("invalid sample")
                kind = "recoverable" if A.stack(c.row()).rank() == A.rank() else "ambiguous"
                if kind != q["result"]["status"]:
                    raise ValueError("rank disagrees with search")
                totals[kind] += 1
                for entry in q["result"]["routes"]:
                    U = sg.identity_matrix(sg.QQ, A.nrows())
                    for i, j, scale in entry.get("operations", []):
                        U.add_multiple_of_row(i, j, sg.QQ(scale))
                    if entry["route"] == "local":
                        dest = entry["destination"]
                        if (not U.is_invertible() or U * A != sg.matrix(sg.QQ, dest["A"])
                                or U * y != sg.vector(sg.QQ, dest["y"])):
                            raise ValueError("Sage transport mismatch")
                        totals["transports"] += 1
    return {"backend": str(sg.version()), "grade": "computational_probe", **totals}
