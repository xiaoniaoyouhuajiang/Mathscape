#!/usr/bin/env python3
"""Sync and integrity-check the vendored `mathscape-gym-core` package and `fixtures/gym`.

Modes:
  --from <synthesis_dir>   Explicitly copy the 62 files listed in `<synthesis_dir>/gym/distribution.json`,
                           plus `distribution.json`, `gym_v1.schema.json`, `CHANGELOG.md`, and `fixtures/`
                           into this Mathscape repository, then verify all digests.
  --check                  Verify vendored files, schema copy, and `fixtures/gym/` against their pinned
                           manifests without touching any external directory (CI-safe).
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys

REPO_ROOT = Path(__file__).resolve().parent.parent
GYM_CRATE_ROOT = REPO_ROOT / "crates" / "mathscape-gym"
VENDOR_ROOT = GYM_CRATE_ROOT / "vendor" / "gym-core"
VENDOR_SYNTHESIS = VENDOR_ROOT / "synthesis"
VENDOR_MANIFEST = VENDOR_ROOT / "distribution.json"
SCHEMA_COPY = GYM_CRATE_ROOT / "schemas" / "gym_v1.schema.json"
CHANGELOG_COPY = GYM_CRATE_ROOT / "schemas" / "CHANGELOG.md"
FIXTURES_DIR = REPO_ROOT / "fixtures" / "gym"
SCHEMA_REL_PATH = "gym/schemas/gym_v1.schema.json"


def sha256_bytes(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def canonical_json_bytes(obj: object) -> bytes:
    return json.dumps(
        obj,
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
        allow_nan=False,
    ).encode("utf-8")


def assert_safe_rel(rel: str) -> Path:
    if not isinstance(rel, str) or not rel or rel.startswith("/") or "\\" in rel:
        raise ValueError(f"unsafe relative path: {rel!r}")
    p = Path(rel)
    if p.is_absolute() or ".." in p.parts:
        raise ValueError(f"unsafe relative path: {rel!r}")
    return p


def assert_no_symlink_under(root: Path, target: Path) -> None:
    if target.is_symlink():
        raise ValueError(f"symlink forbidden: {target}")
    cur = target.parent
    while cur != root and cur != cur.parent:
        if cur.is_symlink():
            raise ValueError(f"symlink directory forbidden: {cur}")
        cur = cur.parent


def sync_from(source_synthesis: Path) -> None:
    src = source_synthesis.resolve()
    manifest_src = src / "gym" / "distribution.json"
    if not manifest_src.is_file():
        raise FileNotFoundError(f"missing source distribution.json: {manifest_src}")

    manifest = json.loads(manifest_src.read_bytes().decode("utf-8"))
    if manifest.get("schema") != "gym-distribution/1" or manifest.get("protocol") != "gym/1":
        raise ValueError("unexpected distribution manifest schema/protocol")

    # Recreate vendor synthesis directory cleanly so stale files never linger.
    if VENDOR_SYNTHESIS.exists():
        shutil.rmtree(VENDOR_SYNTHESIS)
    VENDOR_SYNTHESIS.mkdir(parents=True, exist_ok=True)

    for entry in manifest["files"]:
        rel = assert_safe_rel(entry["path"])
        src_file = src / rel
        assert_no_symlink_under(src, src_file)
        raw = src_file.read_bytes()
        if len(raw) != entry["bytes"] or sha256_bytes(raw) != entry["sha256"]:
            raise ValueError(f"source file digest mismatch before copy: {entry['path']}")
        dst_file = VENDOR_SYNTHESIS / rel
        dst_file.parent.mkdir(parents=True, exist_ok=True)
        dst_file.write_bytes(raw)

    VENDOR_MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    VENDOR_MANIFEST.write_bytes(manifest_src.read_bytes())

    SCHEMA_COPY.parent.mkdir(parents=True, exist_ok=True)
    SCHEMA_COPY.write_bytes((src / SCHEMA_REL_PATH).read_bytes())
    changelog_src = src / "gym" / "CHANGELOG.md"
    if changelog_src.is_file():
        CHANGELOG_COPY.write_bytes(changelog_src.read_bytes())

    # Sync handoff fixtures (index.json + listed fixtures only).
    fixtures_src = src / "gym" / "fixtures"
    index_src = fixtures_src / "index.json"
    if not index_src.is_file():
        raise FileNotFoundError(f"missing source fixtures/index.json: {index_src}")
    index_raw = index_src.read_bytes()
    index_obj = json.loads(index_raw.decode("utf-8"))

    if FIXTURES_DIR.exists():
        shutil.rmtree(FIXTURES_DIR)
    FIXTURES_DIR.mkdir(parents=True, exist_ok=True)
    (FIXTURES_DIR / "index.json").write_bytes(index_raw)

    for item in index_obj["fixtures"]:
        fname = assert_safe_rel(item["file"])
        if len(fname.parts) != 1:
            raise ValueError(f"fixture path must be flat filename: {item['file']!r}")
        src_fix = fixtures_src / fname
        assert_no_symlink_under(fixtures_src, src_fix)
        raw = src_fix.read_bytes()
        if len(raw) != item["bytes"] or sha256_bytes(raw) != item["sha256"]:
            raise ValueError(f"fixture digest mismatch before copy: {item['file']}")
        (FIXTURES_DIR / fname).write_bytes(raw)


def verify_repo() -> dict:
    if not VENDOR_MANIFEST.is_file():
        raise FileNotFoundError(f"missing vendored manifest: {VENDOR_MANIFEST}")
    manifest = json.loads(VENDOR_MANIFEST.read_bytes().decode("utf-8"))

    expected_paths: dict[str, dict] = {}
    for entry in manifest["files"]:
        rel = assert_safe_rel(entry["path"]).as_posix()
        if rel in expected_paths:
            raise ValueError(f"duplicate path in manifest: {rel}")
        expected_paths[rel] = entry

    if len(expected_paths) != manifest["file_count"]:
        raise ValueError(
            f"file_count mismatch: header={manifest['file_count']} list={len(expected_paths)}"
        )

    # Walk vendored synthesis tree strictly: forbid symlinks and unlisted files (ignore __pycache__).
    actual_paths: set[str] = set()
    for p in sorted(VENDOR_SYNTHESIS.rglob("*")):
        if "__pycache__" in p.parts or p.name.endswith(".pyc"):
            continue
        if p.is_symlink():
            raise ValueError(f"symlink forbidden in vendored core: {p}")
        if p.is_file():
            rel = p.relative_to(VENDOR_SYNTHESIS).as_posix()
            actual_paths.add(rel)

    missing = sorted(set(expected_paths) - actual_paths)
    extra = sorted(actual_paths - set(expected_paths))
    if missing:
        raise ValueError(f"missing vendored core files: {missing}")
    if extra:
        raise ValueError(f"unlisted files in vendored core: {extra}")

    recomputed_entries = []
    by_path: dict[str, dict] = {}
    total_bytes = 0
    for rel in sorted(expected_paths):
        expected = expected_paths[rel]
        target = VENDOR_SYNTHESIS / rel
        assert_no_symlink_under(VENDOR_SYNTHESIS, target)
        raw = target.read_bytes()
        digest = sha256_bytes(raw)
        if len(raw) != expected["bytes"] or digest != expected["sha256"]:
            raise ValueError(f"vendored file mismatch: {rel}")
        total_bytes += len(raw)
        rec = {"path": rel, "bytes": len(raw), "sha256": digest}
        recomputed_entries.append([rel, len(raw), digest])
        by_path[rel] = rec

    if total_bytes != manifest["total_bytes"]:
        raise ValueError(f"total_bytes mismatch: {total_bytes} != {manifest['total_bytes']}")

    core_sha = sha256_bytes(canonical_json_bytes(recomputed_entries))
    if core_sha != manifest["core_sha256"]:
        raise ValueError(f"core_sha256 mismatch: {core_sha} != {manifest['core_sha256']}")

    ver_entries = []
    for rel in sorted(manifest["verifier_files"]):
        if rel not in by_path:
            raise ValueError(f"verifier file missing: {rel}")
        e = by_path[rel]
        ver_entries.append([e["path"], e["bytes"], e["sha256"]])
    verifier_sha = sha256_bytes(canonical_json_bytes(ver_entries))
    if verifier_sha != manifest["verifier_sha256"]:
        raise ValueError(f"verifier_sha256 mismatch: {verifier_sha} != {manifest['verifier_sha256']}")

    schema_raw = SCHEMA_COPY.read_bytes()
    schema_sha = sha256_bytes(schema_raw)
    if schema_sha != manifest["schema_sha256"]:
        raise ValueError(f"schema copy mismatch: {schema_sha} != {manifest['schema_sha256']}")
    vendor_schema_raw = (VENDOR_SYNTHESIS / SCHEMA_REL_PATH).read_bytes()
    if schema_raw != vendor_schema_raw:
        raise ValueError("crates/mathscape-gym/schemas/gym_v1.schema.json differs from vendored copy")

    # Verify fixtures/gym/index.json and all fixture files.
    index_path = FIXTURES_DIR / "index.json"
    index_obj = json.loads(index_path.read_bytes().decode("utf-8"))
    for key in ("protocol", "core_sha256", "verifier_sha256", "schema_sha256"):
        expected_val = manifest[key] if key != "core_version" else manifest["version"]
        if index_obj.get(key) != expected_val:
            raise ValueError(f"fixtures/gym/index.json {key} mismatch: {index_obj.get(key)} != {expected_val}")
    if index_obj.get("core_version") != manifest["version"]:
        raise ValueError("fixtures/gym/index.json core_version mismatch")

    listed_fixtures = set()
    for item in index_obj["fixtures"]:
        fname = item["file"]
        listed_fixtures.add(fname)
        fpath = FIXTURES_DIR / fname
        assert_no_symlink_under(FIXTURES_DIR, fpath)
        raw = fpath.read_bytes()
        if len(raw) != item["bytes"] or sha256_bytes(raw) != item["sha256"]:
            raise ValueError(f"fixture mismatch: {fname}")

    actual_fixtures = {
        p.name for p in FIXTURES_DIR.iterdir() if p.is_file() and p.name != "index.json"
    }
    if actual_fixtures != listed_fixtures:
        raise ValueError(
            f"fixtures directory mismatch: extra={sorted(actual_fixtures - listed_fixtures)} "
            f"missing={sorted(listed_fixtures - actual_fixtures)}"
        )

    return {
        "ok": True,
        "protocol": manifest["protocol"],
        "core_version": manifest["version"],
        "file_count": manifest["file_count"],
        "total_bytes": total_bytes,
        "core_sha256": core_sha,
        "verifier_sha256": verifier_sha,
        "schema_sha256": schema_sha,
        "fixture_count": len(listed_fixtures),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--from",
        dest="source",
        type=Path,
        default=None,
        help="Path to source `synthesis/` directory to vendor into mathscape.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify vendored files, schema, and fixtures without copying.",
    )
    args = parser.parse_args(argv)

    if args.source is not None:
        sync_from(args.source)
    elif not args.check:
        parser.error("specify either --from <synthesis_dir> or --check")

    summary = verify_repo()
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
