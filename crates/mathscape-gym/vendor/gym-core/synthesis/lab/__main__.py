"""All networking requires explicit --live and loopback-only settings."""
import argparse
import json
from pathlib import Path
import sys

from .audit import sage_check
from .core import Reject, blind, check, strict_json
from .evaluation import K, evaluate, replay_client
from .packet import SEED, hint, replay, save
from .proposer import Local, collect
from .v2 import audit as audit2, exchange, packet as v2
from .v3 import audit as audit3, exchange as exchange3, packet as v3
from .v4 import audit as audit4, exchange as exchange4, packet as v4, pose as pose4


def _packet_tier(folder):
    ver = v2.manifest(folder).get("version")
    if ver == v4.VERSION:
        return "v4"
    if ver == v3.VERSION:
        return "v3"
    if ver == v2.VERSION:
        return "v2"
    return "v1"


def run(args):
    name = args.command
    if name == "generate":
        fn = {
            "v1": save,
            "v2": v2.save,
            "v3": v3.save,
            "v4": v4.save,
        }[args.version]
        return fn(args.out, args.seed)
    if name in ("export-requests", "export-requests-v2", "export-requests-v3"):
        suite = ("v3" if name == "export-requests-v3"
                 else "v2" if name == "export-requests-v2" else args.suite)
        fn = {"v1": exchange.save, "v2": exchange3.save, "v3": exchange4.save}[suite]
        return fn(args.out)
    if name in ("replay", "hint", "sage-check"):
        tier = _packet_tier(args.folder)
    if name == "replay":
        fn = {"v1": replay, "v2": v2.replay, "v3": v3.replay, "v4": v4.replay}[tier]
        return fn(args.folder)
    if name == "hint":
        fn = {"v1": hint, "v2": v2.hint, "v3": v3.hint, "v4": v4.hint}[tier]
        return fn(args.folder, args.id, args.level)
    if name == "sage-check":
        fn = {
            "v1": sage_check,
            "v2": audit2.sage_check,
            "v3": audit3.sage_check,
            "v4": audit4.sage_check,
        }[tier]
        return fn(args.folder)
    if name in ("benchmark", "benchmark-v2", "benchmark-v3"):
        suite = ("v3" if name == "benchmark-v3"
                 else "v2" if name == "benchmark-v2" else args.suite)
        if suite in ("v2", "v3"):
            if getattr(args, "live", False):
                raise Reject("--live is only supported on v1 loopback evaluation")
            payload = strict_json(args.responses.read_bytes()) if args.responses else None
            default_origin = f"deterministic_baseline_{suite}"
            origin = (args.origin if args.origin is not None
                      else ("external" if args.responses else default_origin))
            mod = exchange4 if suite == "v3" else exchange3
            return mod.benchmark(payload, origin)
        if args.responses:
            return exchange.benchmark(
                strict_json(args.responses.read_bytes()),
                args.origin if args.origin is not None else "external",
            )
        if args.origin is not None:
            raise Reject("--origin requires --responses")
        client = Local() if args.live else replay_client()
        return evaluate(client, "live_loopback" if args.live else "synthetic_public_heuristic")
    q = strict_json(args.question.read_bytes())
    if name == "pose-check":
        supplied = strict_json(args.witness.read_bytes()) if args.witness else None
        if args.witness and supplied is None:
            raise Reject("null_witness")
        return pose4.check_prediction(q, args.prediction, supplied)
    if name == "solve":
        return blind(q)
    if name == "verify":
        check(q, strict_json(args.proof.read_bytes()))
        return {"verified": True, "grade": "exact_instance"}
    client = Local() if args.live else replay_client()
    result = collect(client, q, K)
    proposals = [t["record"] for t in result["trials"] if t["status"] == "accepted"]
    result["fallback"] = not proposals
    if proposals:
        result["selected"] = proposals[0]
    else:
        try:
            result["selected"] = blind(q)
        except Reject as exc:
            if str(exc) != "unsolved":
                raise
            result["selected"] = None
    result["status"] = "checked" if result["selected"] else "unknown"
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description="RDTX teaching and proposal experiments")
    cmds = parser.add_subparsers(dest="command", required=True)
    gen = cmds.add_parser("generate")
    gen.add_argument("--seed", type=int, default=SEED)
    gen.add_argument("--out", type=Path, required=True)
    gen.add_argument("--version", choices=("v1", "v2", "v3", "v4"), default="v1")

    exp = cmds.add_parser("export-requests")
    exp.add_argument("--out", type=Path, required=True)
    exp.add_argument("--suite", choices=("v1", "v2", "v3"), default="v1")
    cmds.add_parser("export-requests-v2").add_argument("--out", type=Path, required=True)
    cmds.add_parser("export-requests-v3").add_argument("--out", type=Path, required=True)

    pose_cmd = cmds.add_parser("pose-check")
    pose_cmd.add_argument("question", type=Path)
    pose_cmd.add_argument("--prediction", required=True, choices=pose4.ALL_PREDICTIONS)
    pose_cmd.add_argument("--witness", type=Path)

    for name in ("hint", "replay", "sage-check"):
        cmd = cmds.add_parser(name)
        cmd.add_argument("folder", type=Path)
        if name == "hint":
            cmd.add_argument("id")
            cmd.add_argument("--level", type=int, choices=range(5), required=True)

    for name in ("solve", "verify", "assist", "benchmark"):
        cmd = cmds.add_parser(name)
        if name != "benchmark":
            cmd.add_argument("question", type=Path)
        if name == "verify":
            cmd.add_argument("proof", type=Path)
        if name in ("assist", "benchmark"):
            mode = cmd.add_mutually_exclusive_group()
            mode.add_argument("--live", action="store_true",
                              help="use explicitly configured loopback service")
            if name == "benchmark":
                mode.add_argument("--responses", type=Path)
                cmd.add_argument("--origin")
                cmd.add_argument("--suite", choices=("v1", "v2", "v3"), default="v1")

    for alias in ("benchmark-v2", "benchmark-v3"):
        b_cmd = cmds.add_parser(alias)
        b_cmd.add_argument("--responses", type=Path)
        b_cmd.add_argument("--origin")

    try:
        result = run(parser.parse_args(argv))
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"rejected: {exc}", file=sys.stderr)
        return 1
    print(result if isinstance(result, str)
          else json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
