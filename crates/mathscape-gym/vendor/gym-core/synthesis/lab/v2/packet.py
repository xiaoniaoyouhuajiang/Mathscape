"""Versioned offline packet with a single source of truth for the five stages."""
import json
from pathlib import Path
import re

from ...experiment import encode, digest
from ..core import need, strict_json, check, inspect
from ...discovery.packet import source_hash as parent_hash
from ..quality import SEED
from . import lessons, materials

VERSION = "rdtx-lab/v2"


def dump(obj):
    return json.dumps(obj,ensure_ascii=False,sort_keys=True,indent=2)+"\n"


def source_hash():
    here = Path(__file__).parent
    paths = [*here.glob("*.py"),*here.parent.glob("*.py")]
    # Freeze versioned inputs just as lab/v1 does. Replay still rebuilds every file.
    def original(path):
        rel = str(path.relative_to(here.parent))
        old = here.parent/"legacy_v2"/(rel.replace("/", "_")+".src")
        return rel, digest((old if old.is_file() else path).read_text("utf-8"))
    return digest(encode([parent_hash(),dict(map(original, paths))]))


def render(page):
    parts = ["### "+" 与 ".join(page["ids"])]
    for step in page["stages"]:
        parts += [f"#### {step['index']}　{step['title']}",step["text"]]
        data = step["data"]
        if "timelines" in data:
            lines = ["| 题号 | 按了几次 | 实际在读哪些起点 | 读数 |","|---|---:|---|---|"]
            for qid in page["ids"]:
                rows = data["timelines"][qid]
                for row in rows:
                    lines.append(f"| {qid} | {row['t']} | {'，'.join(row['sums'])} | "
                                 f"{'，'.join(row['readings'])} |")
            parts.append("\n".join(lines))
        if "graph_mermaid" in data:
            parts.append("```mermaid\n"+data["graph_mermaid"].strip()+"\n```")
    return "\n\n".join(parts)


def build(seed=SEED):
    need(type(seed) is int,"invalid_seed")
    files, reviews, audit = {}, [], []
    labels = {"practice":"第一组", "holdout":"第二组",
              "foundations":"再试几题", "dynamics":"按钮与读数"}
    sheets = {name:{} for name in labels}
    for split,kind,items,quality in materials.groups(seed):
        for item in items:
            public, qid = item["public"], item["id"]
            record = {k:item[k] for k in ("action","proof")}
            check(public,record)
            sheet = sheets[split]
            sheet[qid] = materials.question(kind,inspect(public)[1])
            files[f"reader/{split}/{qid}.json"] = encode(public)+"\n"
            files[f"teacher/proofs/{qid}.json"] = dump(record)
            if "extra" in item:
                files[f"teacher/facts/{qid}.json"] = dump(item["extra"])
            hs = lessons.hints(kind,item)
            need(len(hs)==5 and len(set(hs))==5,"hint_count")
            files[f"teacher/hints/{qid}.json"] = dump(hs)
        page = lessons.review(kind,items)
        page["section"] = split
        reviews.append(page)
        audit.append({"ids":page["ids"],"metrics":quality})
    for name, label in labels.items():
        sheet = sheets[name]
        parts = ["# "+label,"每题独立，先记下自己的第一步。"]
        for qid in sorted(sheet):
            parts.extend(["## "+qid,sheet[qid]])
        files[f"reader/{name}/sheet.md"] = "\n\n".join(parts)+"\n"
    guide = ["# 回到自己写的第一步","先读前两段，动手试一次。再看只改一处，刚才的办法还管不管用。"]
    for name,label in labels.items():
        guide.append("## "+label)
        guide.extend(render(p) for p in reviews if p["section"]==name)
    files["teacher/guide.md"] = "\n\n".join(guide)+"\n"
    files["teacher/guide.json"] = dump({"schema":"causal-review/v1","reviews":reviews})
    files["teacher/quality.json"] = dump(audit)
    summary = {key:len(sheet) for key,sheet in sheets.items()}
    manifest = {"version":VERSION, "seed":seed, "source_sha256":source_hash(),
                "summary":summary,"files":{k:digest(v) for k,v in files.items()}}
    files["manifest.json"] = dump(manifest)
    return files,summary


def save(folder,seed=SEED):
    files,summary = build(seed)
    folder.mkdir(parents=True,exist_ok=False)
    for path,data in files.items():
        target = folder/path
        target.parent.mkdir(parents=True,exist_ok=True)
        with target.open("xb") as out:
            out.write(data.encode())
    return summary


def manifest(folder):
    data = strict_json((folder/"manifest.json").read_bytes())
    need(type(data) is dict,"invalid_manifest")
    return data


def replay(folder):
    meta = manifest(folder)
    need(meta.get("version")==VERSION,"wrong_version")
    need(meta.get("source_sha256")==source_hash(),"source_changed")
    files,summary = build(meta.get("seed"))
    actual = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    need(actual==set(files),"changed_file_set")
    for path,data in files.items():
        need((folder/path).read_bytes()==data.encode(),"changed_file "+path)
    return summary


def hint(folder,qid,level):
    need(re.fullmatch("[QBFT][0-9]{2}",qid) and 0<=level<=4,"invalid_hint")
    path = f"teacher/hints/{qid}.json"
    content = (folder/path).read_text("utf-8")
    need(manifest(folder)["files"].get(path)==digest(content),"changed_hint")
    return strict_json(content)[level]
