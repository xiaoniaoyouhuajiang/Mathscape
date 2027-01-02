"""Run from docs/ using python3 -m synthesis.discovery."""
import argparse
import json
from pathlib import Path
import sys

from ..__main__ import read
from ..domains.observation import Problem, TASK
from ..domains.verifier import InvalidCertificate
from .evaluation import benchmark, sage_check
from .induction import induce
from .packet import DEFAULT_SEED, replay, save
from .reverse import NoContrast, contrast, pose
from .search import Budget, search, validate_route


def run(args):
    command = args.command
    if command == "generate":
        return save(args.out, args.seed)
    if command == "replay":
        return replay(args.folder)
    if command == "sage-check":
        return sage_check(args.folder)
    if command == "benchmark":
        return benchmark(args.seed)
    if command == "induce":
        return induce()

    obj = read(args.problem)
    if command == "pose":
        if (not isinstance(obj, dict) or set(obj) != {"field", "A", "y"}
                or not isinstance(obj["A"], list) or not obj["A"]
                or not isinstance(obj["A"][0], list)):
            raise ValueError("expect an observation model with only field, A, y")
        raw = Problem.parse(dict(obj, task=TASK, c=[0]*len(obj["A"][0])))
        return pose(raw.A, raw.y, limit=args.limit)

    p = Problem.parse(obj)
    if command == "reverse":
        proof = read(args.certificate)
        if isinstance(proof, dict) and "routes" in proof:
            routes = proof["routes"]
            if not isinstance(routes, list) or not routes:
                raise InvalidCertificate("expected at least one proof")
            validate_route(p, routes[0])
            proof = routes[0]["certificate"]
        return contrast(p, proof)
    if command == "check":
        report = read(args.report)
        if not isinstance(report, dict) or not isinstance(report.get("budget"), dict):
            raise InvalidCertificate("invalid search report")
        settings = report["budget"]
        if set(settings) != set(vars(Budget())):
            raise InvalidCertificate("invalid budget fields")
        if not report.get("routes") or not isinstance(report["routes"], list):
            raise InvalidCertificate("no checked route")
        for entry in report["routes"]:
            validate_route(p, entry)
        # Includes costs, rejected trials, branches and ranking.
        if report != search(p, Budget(**settings)):
            raise InvalidCertificate("search replay mismatch")
        return {"checked_routes": len(report["routes"]), "grade": "exact_rational_witness"}
    return search(p, Budget(args.support, args.trials, args.depth, args.states))


def main(argv=None):
    parser = argparse.ArgumentParser(description="Bounded synthesis on rational observations")
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("search", "check", "reverse", "pose"):
        cmd = sub.add_parser(name)
        cmd.add_argument("problem", type=Path)
        if name == "check":
            cmd.add_argument("report", type=Path)
        if name == "reverse":
            cmd.add_argument("certificate", type=Path)
        if name == "pose":
            cmd.add_argument("--limit", type=int, default=600)
        if name == "search":
            for key, default in vars(Budget()).items():
                cmd.add_argument("--" + key, default=default, type=int)
    for name in ("generate", "benchmark"):
        cmd = sub.add_parser(name)
        cmd.add_argument("--seed", type=int, default=DEFAULT_SEED)
        if name == "generate":
            cmd.add_argument("--out", type=Path, required=True)
    for name in ("replay", "sage-check"):
        sub.add_parser(name).add_argument("folder", type=Path)
    sub.add_parser("induce")
    try:
        data = run(parser.parse_args(argv))
    except (NoContrast, InvalidCertificate) as exc:
        print(f"rejected: {exc}", file=sys.stderr)
        return 1
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
