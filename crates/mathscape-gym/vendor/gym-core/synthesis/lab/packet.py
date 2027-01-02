"""Deterministic assembly. Only reader/ is intended for blind attempts."""
from pathlib import Path
import json

from ..experiment import digest, encode
from ..discovery.packet import source_hash as parent_hash
from .core import inspect, check, need, strict_json
from .quality import SEED, choose
from .evaluation import evaluate, replay_client, FIXTURE

VERSION = "rdtx-lab/v1"


def source_hash():
    # The original packet fingerprints every .py at this level. Preserve the
    # four pre-v2 inputs, still regenerate and byte-check every v1 output.
    here = Path(__file__).parent
    def source(p):
        if p.name in ("core.py", "__main__.py", "packet.py", "observation.py"):
            return here / "legacy_v1" / (p.name + ".src")
        return p
    return digest(encode([parent_hash(), {p.name:digest(source(p).read_text("utf-8"))
                                          for p in here.glob("*.py")}]))


def build(seed=SEED):
    need(type(seed) is int,"invalid_seed")
    batches, stats = choose(seed)
    files, audits = {}, []
    guide = ["# 校准实验 · 对照复盘", "",
             "先合上答案，指一指自己最先想试的那一步。下面每对题都只改一个条件。"
             "R 表示现在怎样描述问题，D 是用已知条件推一步，T 是换一种描述再带回结果，"
             "X 是自己新造的量或构造。图中每条边都对应一条可核对的关系。其他正确解法也成立。", ""]
    for split, batch in batches.items():
        sides = [pair.sides() for pair in batch]
        reading = [item for pair in sides for item in pair]
        reading.sort(key=lambda item: digest(str(seed) + encode(item["public"])))
        sheet = ["# 校准实验", "", "每题独立。请写下你最先想试的办法和一次实际检验。", ""]
        for i,item in enumerate(reading,1):
            qid = ("Q" if split=="practice" else "B") + f"{i:02d}"
            item["id"] = qid
            q = item["public"]
            d,p = inspect(q)
            record = {k:item[k] for k in ("action","proof")}
            check(q,record)
            sheet += ["## " + qid, "", d.statement(p), ""]
            files[f"reader/{split}/{qid}.json"] = encode(q) + "\n"
            files[f"teacher/proofs/{qid}.json"] = encode(record) + "\n"
            files[f"teacher/hints/{qid}.json"] = encode(d.hints(p,record)) + "\n"
        files[f"reader/{split}/sheet.md"] = "\n".join(sheet)
        guide.append("## " + ("练习" if split=="practice" else "留出") + "\n")
        for pair,items in zip(batch,sides):
            d,_ = inspect(pair.questions[0])
            guide.append(d.review(items))
            audits.append({"ids":[s["id"] for s in items], "task":d.TASK, "split":split,
                           "metrics":pair.metrics,"structure":pair.structure})
    files["teacher/guide.md"] = "\n".join(guide)
    files["teacher/quality.json"] = json.dumps({"stats":stats,"pairs":audits},
                                               ensure_ascii=False, indent=2,sort_keys=True)+"\n"
    benchmark = evaluate(replay_client(), "synthetic_public_heuristic")
    need(not benchmark["metrics"]["all"]["request_errors"], "incomplete_replay")
    files["teacher/benchmark.json"] = json.dumps(benchmark, sort_keys=True, indent=2)+"\n"
    manifest = {"proposals_sha256": digest(FIXTURE.read_text("utf-8")), "version":VERSION, "seed":seed, "source_sha256":source_hash(),
                "files":{name:digest(body) for name,body in files.items()}}
    files["manifest.json"] = json.dumps(manifest,sort_keys=True,indent=2)+"\n"
    return files, stats


def save(folder,seed=SEED):
    files, stats = build(seed)
    folder.mkdir(parents=True, exist_ok=False)
    for name, body in files.items():
        path = folder/name
        path.parent.mkdir(parents=True,exist_ok=True)
        with path.open("xb") as out:
            out.write(body.encode())
    return stats


def replay(folder):
    meta = strict_json((folder/"manifest.json").read_bytes())
    need(type(meta) is dict and meta.get("version")==VERSION,"wrong_version")
    need(meta.get("source_sha256")==source_hash(),"source_changed")
    files,stats = build(meta.get("seed"))
    paths = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    need(set(files)==paths, "changed_file_set")
    for name, body in files.items():
        need((folder/name).read_bytes()==body.encode(),f"changed_file {name}")
    return stats


def hint(folder,qid,level):
    need(qid in {f"{prefix}{i:02d}" for prefix in ("Q","B") for i in range(1,7)}
         and type(level) is int and 0<=level<=4, "invalid_hint")
    path = f"teacher/hints/{qid}.json"
    content = (folder/path).read_text("utf-8")
    meta = strict_json((folder/"manifest.json").read_bytes())
    need(digest(content)==meta["files"].get(path), "changed_hint")
    return strict_json(content)[level]
