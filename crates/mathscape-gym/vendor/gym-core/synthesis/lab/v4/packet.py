"""Versioned offline packet for rdtx-lab/v4 (Direction B: Farkas duality & tightness)."""
import json
from pathlib import Path
import re

from ...discovery.packet import source_hash as parent_hash
from ...experiment import digest, encode
from ..core import check, inspect, need, strict_json
from ..quality import SEED
from . import lessons, materials

VERSION = "rdtx-lab/v4"


def dump(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n"


def source_hash():
    here = Path(__file__).parent
    paths = [
        *here.glob("*.py"),
        *here.parent.glob("*.py"),
        *here.parent.glob("v2/*.py"),
        *here.parent.glob("v3/*.py"),
    ]

    def entry(path):
        rel = str(path.relative_to(here.parent))
        old = here.parent / "legacy_v4" / (rel.replace("/", "_") + ".src")
        return rel, digest((old if old.is_file() else path).read_text("utf-8"))

    return digest(encode([parent_hash(), dict(map(entry, sorted(paths)))]))


def render(page):
    parts = ["### " + " 与 ".join(page["ids"])]
    for step in page["stages"]:
        parts += [f"#### {step['index']}　{step['title']}", step["text"]]
    return "\n\n".join(parts)


def build(seed=SEED):
    need(type(seed) is int, "invalid_seed")
    files, reviews, audit = {}, [], []
    labels = {
        "duality": "三楼 · 报价缝隙与管网咽喉",
        "tightness": "三楼 · 等号撞车与缩放探底",
    }
    sheets = {name: {} for name in labels}
    for split, kind, items, quality in materials.groups(seed):
        for item in items:
            public, qid = item["public"], item["id"]
            record = {k: item[k] for k in ("action", "proof")}
            check(public, record)
            d, p = inspect(public)
            sheets[split][qid] = d.statement(p)
            files[f"reader/{split}/{qid}.json"] = encode(public) + "\n"
            files[f"teacher/proofs/{qid}.json"] = dump(record)
            if "extra" in item:
                files[f"teacher/facts/{qid}.json"] = dump(item["extra"])
            hs = d.hints(p, record)
            need(len(hs) == 5 and len(set(hs)) == 5, "hint_count")
            files[f"teacher/hints/{qid}.json"] = dump(hs)
        page = lessons.review(items)
        page["section"] = split
        reviews.append(page)
        audit.append({"ids": page["ids"], "kind": kind, "metrics": quality})
    for name, label in labels.items():
        sheet = sheets[name]
        parts = ["# " + label, "每题独立，先写下你的直觉判断与第一步试探。"]
        for qid in sorted(sheet):
            parts.extend(["## " + qid, sheet[qid]])
        files[f"reader/{name}/sheet.md"] = "\n\n".join(parts) + "\n"
    guide = [
        "# 回到自己写的第一步 · 对偶与紧性显影",
        "前三段只看具体数字如何互锁或翻盘；第四段再贴学术名牌，第五段打通跨领域结构。",
    ]
    for name, label in labels.items():
        guide.append("## " + label)
        guide.extend(render(p) for p in reviews if p["section"] == name)
    files["teacher/guide.md"] = "\n\n".join(guide) + "\n"
    files["teacher/guide.json"] = dump({"schema": "causal-review/v1", "reviews": reviews})
    files["teacher/quality.json"] = dump(audit)
    summary = {key: len(sheet) for key, sheet in sheets.items()}
    manifest = {
        "version": VERSION,
        "seed": seed,
        "source_sha256": source_hash(),
        "summary": summary,
        "files": {k: digest(v) for k, v in files.items()},
    }
    files["manifest.json"] = dump(manifest)
    return files, summary


def save(folder, seed=SEED):
    files, summary = build(seed)
    folder.mkdir(parents=True, exist_ok=False)
    for path, data in files.items():
        target = folder / path
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as out:
            out.write(data.encode())
    return summary


def manifest(folder):
    data = strict_json((folder / "manifest.json").read_bytes())
    need(type(data) is dict, "invalid_manifest")
    return data


def replay(folder):
    meta = manifest(folder)
    need(meta.get("version") == VERSION, "wrong_version")
    need(meta.get("source_sha256") == source_hash(), "source_changed")
    files, summary = build(meta.get("seed"))
    actual = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    need(actual == set(files), "changed_file_set")
    for path, data in files.items():
        need((folder / path).read_bytes() == data.encode(), "changed_file " + path)
    return summary


def hint(folder, qid, level):
    need(re.fullmatch("D[0-9]{2}", qid) and 0 <= level <= 4, "invalid_hint")
    path = f"teacher/hints/{qid}.json"
    content = (folder / path).read_text("utf-8")
    need(manifest(folder)["files"].get(path) == digest(content), "changed_hint")
    return strict_json(content)[level]
