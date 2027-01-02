"""Self-contained core distribution manifest builder and integrity verifier for `mathscape-gym-core`.

All file digests are computed strictly on raw UTF-8 bytes (`sha256:<64 lowercase hex>`) without
re-serializing, stripping BOMs, or normalizing line endings.
"""
import argparse
import json
from pathlib import Path
import sys

from .contracts import (
    CORE_VERSION,
    POLICY_VERSION,
    PROTOCOL_VERSION,
    canonical_json_bytes,
    sha256_bytes,
)

SYNTHESIS_ROOT = Path(__file__).resolve().parent.parent
GYM_ROOT = Path(__file__).resolve().parent
DISTRIBUTION_PATH = GYM_ROOT / "distribution.json"
SCHEMA_REL_PATH = "gym/schemas/gym_v1.schema.json"

VERIFIER_REL_PATHS = (
    "domains/observation.py",
    "domains/verifier.py",
    "lab/core.py",
    "lab/observation.py",
    "lab/affine.py",
    "lab/v2/temporal.py",
    "lab/v3/matrix.py",
    "lab/v4/farkas.py",
    "lab/v4/inequality.py",
    "gym/contracts.py",
    "gym/domains.py",
    "gym/verifiers.py",
)

CORE_GYM_PY = (
    "gym/__init__.py",
    "gym/contracts.py",
    "gym/domains.py",
    "gym/generators.py",
    "gym/verifiers.py",
    "gym/worker.py",
    "gym/distribution.py",
)


def _iter_core_rel_paths(root: Path = SYNTHESIS_ROOT) -> list[str]:
    rels: set[str] = set()
    for fixed in ("__init__.py", "experiment.py", *CORE_GYM_PY):
        p = root / fixed
        if p.exists():
            rels.add(fixed)
    for pattern in (
        "domains/*.py",
        "discovery/*.py",
        "lab/*.py",
        "lab/v2/*.py",
        "lab/v3/*.py",
        "lab/v4/*.py",
    ):
        for p in sorted(root.glob(pattern)):
            if p.name.startswith("."):
                continue
            rels.add(p.relative_to(root).as_posix())
    schema_p = root / SCHEMA_REL_PATH
    if schema_p.exists():
        rels.add(SCHEMA_REL_PATH)
    return sorted(rels)


def _safe_read_raw(root: Path, rel: str) -> bytes:
    if not isinstance(rel, str) or not rel or rel.startswith("/") or ".." in Path(rel).parts:
        raise ValueError(f"unsafe relative path: {rel!r}")
    root_res = root.resolve()
    target = root / rel
    if target.is_symlink():
        raise ValueError(f"symlink forbidden in distribution: {rel}")
    # Also ensure no parent directory component inside root is a symlink
    cur = target.parent
    while cur != root and cur != cur.parent:
        if cur.is_symlink():
            raise ValueError(f"symlink parent forbidden in distribution: {rel}")
        cur = cur.parent
    target_res = target.resolve()
    if root_res not in target_res.parents:
        raise ValueError(f"path escapes synthesis root: {rel}")
    if not target_res.is_file():
        raise FileNotFoundError(f"missing distribution file: {rel}")
    return target_res.read_bytes()


def compute_live_digests(root: Path = SYNTHESIS_ROOT) -> tuple[str, str, str, list[dict]]:
    """Compute `(core_sha256, verifier_sha256, schema_sha256, file_entries)` from raw bytes on disk."""
    rels = _iter_core_rel_paths(root)
    entries = []
    by_path: dict[str, dict] = {}
    for rel in rels:
        raw = _safe_read_raw(root, rel)
        entry = {
            "path": rel,
            "bytes": len(raw),
            "sha256": sha256_bytes(raw),
        }
        entries.append(entry)
        by_path[rel] = entry

    core_sha = sha256_bytes(canonical_json_bytes([
        [e["path"], e["bytes"], e["sha256"]] for e in entries
    ]))

    ver_entries = []
    for rel in sorted(VERIFIER_REL_PATHS):
        if rel not in by_path:
            raise FileNotFoundError(f"missing verifier core file: {rel}")
        e = by_path[rel]
        ver_entries.append([e["path"], e["bytes"], e["sha256"]])
    verifier_sha = sha256_bytes(canonical_json_bytes(ver_entries))

    if SCHEMA_REL_PATH in by_path:
        schema_sha = by_path[SCHEMA_REL_PATH]["sha256"]
    else:
        schema_sha = sha256_bytes(b"")

    return core_sha, verifier_sha, schema_sha, entries


def build_manifest(root: Path = SYNTHESIS_ROOT) -> dict:
    core_sha, verifier_sha, schema_sha, entries = compute_live_digests(root)
    if SCHEMA_REL_PATH not in {e["path"] for e in entries}:
        raise FileNotFoundError(f"required schema missing: {SCHEMA_REL_PATH}")
    return {
        "schema": "gym-distribution/1",
        "name": "mathscape-gym-core",
        "version": CORE_VERSION,
        "protocol": PROTOCOL_VERSION,
        "policy_version": POLICY_VERSION,
        "entry": "synthesis.gym.worker",
        "required_python": ">=3.11",
        "optional_capabilities": ["sagemath", "sympy", "numpy", "scipy", "cvxopt", "z3", "egglog"],
        "schema_path": SCHEMA_REL_PATH,
        "schema_sha256": schema_sha,
        "verifier_sha256": verifier_sha,
        "core_sha256": core_sha,
        "verifier_files": list(VERIFIER_REL_PATHS),
        "file_count": len(entries),
        "total_bytes": sum(e["bytes"] for e in entries),
        "files": entries,
    }


def write_manifest(path: Path = DISTRIBUTION_PATH, root: Path = SYNTHESIS_ROOT) -> dict:
    manifest = build_manifest(root)
    raw = (json.dumps(manifest, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode("utf-8")
    path.write_bytes(raw)
    return manifest


def verify_manifest(path: Path = DISTRIBUTION_PATH, root: Path = SYNTHESIS_ROOT) -> tuple[bool, list[str]]:
    errors: list[str] = []
    if not path.is_file() or path.is_symlink():
        return False, [f"missing_or_symlink_manifest:{path}"]
    try:
        manifest = json.loads(path.read_bytes().decode("utf-8"))
    except Exception as exc:
        return False, [f"invalid_manifest_json:{exc}"]

    if manifest.get("schema") != "gym-distribution/1":
        errors.append("invalid_distribution_schema")
    if manifest.get("protocol") != PROTOCOL_VERSION:
        errors.append("protocol_mismatch")
    if manifest.get("entry") != "synthesis.gym.worker":
        errors.append("entry_mismatch")

    files = manifest.get("files")
    if not isinstance(files, list) or not files:
        return False, errors + ["missing_files_list"]

    seen: set[str] = set()
    by_path: dict[str, dict] = {}
    for entry in files:
        if not isinstance(entry, dict):
            errors.append("invalid_file_entry")
            continue
        rel = entry.get("path")
        if rel in seen:
            errors.append(f"duplicate_path:{rel}")
            continue
        seen.add(rel)
        try:
            raw = _safe_read_raw(root, rel)
        except Exception as exc:
            errors.append(f"file_error:{rel}:{exc}")
            continue
        if len(raw) != entry.get("bytes"):
            errors.append(f"size_mismatch:{rel}:{len(raw)}!={entry.get('bytes')}")
        actual_sha = sha256_bytes(raw)
        if actual_sha != entry.get("sha256"):
            errors.append(f"sha256_mismatch:{rel}")
        by_path[rel] = {"path": rel, "bytes": len(raw), "sha256": actual_sha}

    if not errors:
        live_core, live_ver, live_schema, live_entries = compute_live_digests(root)
        if manifest.get("core_sha256") != live_core:
            errors.append("core_sha256_mismatch")
        if manifest.get("verifier_sha256") != live_ver:
            errors.append("verifier_sha256_mismatch")
        if manifest.get("schema_sha256") != live_schema:
            errors.append("schema_sha256_mismatch")
        if {e["path"] for e in live_entries} != seen:
            errors.append("file_set_drift")

    return len(errors) == 0, errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build or verify mathscape-gym-core distribution manifest.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--write", action="store_true", help="Write distribution.json from current core files.")
    group.add_argument("--verify", action="store_true", help="Verify distribution.json against raw bytes on disk.")
    args = parser.parse_args(argv)

    if args.write:
        manifest = write_manifest()
        print(json.dumps({
            "action": "wrote",
            "path": str(DISTRIBUTION_PATH),
            "file_count": manifest["file_count"],
            "total_bytes": manifest["total_bytes"],
            "core_sha256": manifest["core_sha256"],
            "verifier_sha256": manifest["verifier_sha256"],
            "schema_sha256": manifest["schema_sha256"],
        }, ensure_ascii=False))
        return 0

    ok, errs = verify_manifest()
    if ok:
        manifest = json.loads(DISTRIBUTION_PATH.read_bytes().decode("utf-8"))
        print(json.dumps({
            "action": "verified",
            "ok": True,
            "file_count": manifest["file_count"],
            "core_sha256": manifest["core_sha256"],
        }, ensure_ascii=False))
        return 0
    print(json.dumps({"action": "verified", "ok": False, "errors": errs}, ensure_ascii=False), file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
