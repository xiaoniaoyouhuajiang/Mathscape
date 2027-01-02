"""Separate plain questions, hidden proof search, and independent experiments."""
import json
from pathlib import Path

from ..domains.observation import Problem, dot, vector
from ..experiment import digest, encode, source_hash as base_hash
from .reverse import family

VERSION = "observation-discovery/v1"
DEFAULT_SEED = 20270101
SPLITS = {"practice": (5, 6), "holdout": (7, 8)}


def source_hash():
    sources = {p.name: digest(p.read_text("utf-8"))
               for p in Path(__file__).parent.glob("*.py")}
    return digest(encode([base_hash(), sources]))


def form(row):
    terms = []
    for name, q in zip("abcdefghijklmnop", row):
        if q:
            op = "-" if q < 0 else ("+" if terms else "")
            factor = "" if abs(q) == 1 else str(abs(q)) + "·"
            terms.append(op + factor + name)
    return "".join(terms) or "0"


def statement(p):
    lines = [f"以下 {len(p.c)} 个量是固定的有理数，允许为负。每行都是一次精确观测。", ""]
    lines.extend(f"- {form(r)} = {b}" for r, b in zip(p.A, p.y))
    lines.extend(["", f"只用这些信息，能唯一确定 {form(p.c)} 吗？请给出可以核对的理由。"])
    return "\n".join(lines)


def explanation(p, entry):
    cert = entry["certificate"]
    if cert["kind"] == "recoverable":
        coeffs = "，".join(cert["weights"])
        text = f"按原题顺序将观测式分别乘以（{coeffs}）并相加。左端是 {form(p.c)}，右端是 {cert['value']}。"
    else:
        x, z = [vector(cert[k], len(p.c)) for k in ("x", "other")]
        text = (f"按字母顺序，两组解（{'，'.join(cert['x'])}）和（{'，'.join(cert['other'])}）"
                f"都满足观测。目标值分别为 {dot(p.c, x)} 和 {dot(p.c, z)}。")
    ops = entry.get("operations", [])
    if ops:
        steps = [f"第 {i+1} 行加上第 {j+1} 行的 {v} 倍" for i, j, v in ops]
        text += "\n\n另一种起手方式是" + "，再".join(steps) + "。两边一起变换，保留被用来消元的行。"
    return text


def build(seed=DEFAULT_SEED):
    if type(seed) is not int:
        raise ValueError("expected integer seed")
    files = {}
    guide = ["# 核对页 · 含全部题目的解法", "",
             "先记录第一念，接受任何正确的解法。下方只给一种核验方式。"
             "试做结束后，找出只差一行的两题，解释为何这一行能改变判断。", ""]
    count = 0
    for split, sizes in SPLITS.items():
        groups = [family(seed, n, mixed=n in (6, 7)) for n in sizes]
        items = [q for g in groups for q in g["questions"]]
        items.sort(key=lambda q: digest(str(seed) + encode(q["public"])))
        sheet = ["# 校准记录", "", "各题独立。先在空白手稿上尝试，保留改动前的思路。", ""]
        for q in items:
            count += 1
            qid = f"P{count:02d}"
            q["id"] = qid
            p = Problem.parse(q["public"])
            files[f"reader/{split}/{qid}.json"] = encode(q["public"]) + "\n"
            sheet.extend([f"## {qid}", "", statement(p), ""])
            route = q["result"]["routes"][0]
            files[f"teacher/{qid}.json"] = encode(route["certificate"]) + "\n"
            guide.extend([f"## {qid}", "", explanation(p, route), ""])
        files[f"reader/{split}/sheet.md"] = "\n".join(sheet)
        for n, group in zip(sizes, groups):
            files[f"teacher/{n}.json"] = encode(group) + "\n"
    files["teacher/guide.md"] = "\n".join(guide)
    manifest = {"version": VERSION, "seed": seed, "source_sha256": source_hash(),
                "families": sum(map(len, SPLITS.values())), "questions": count,
                "files": {name: digest(body) for name, body in files.items()}}
    files["manifest.json"] = json.dumps(manifest, sort_keys=True, indent=2) + "\n"
    return files, {k: manifest[k] for k in ("version", "seed", "families", "questions")}


def save(folder, seed):
    files, summary = build(seed)
    folder.mkdir(parents=True, exist_ok=False)
    for filename, body in files.items():
        path = folder / filename
        path.parent.mkdir(exist_ok=True, parents=True)
        with path.open("xb") as stream:
            stream.write(body.encode())
    return summary


def replay(folder):
    data = json.loads((folder / "manifest.json").read_bytes())
    if not isinstance(data, dict) or data.get("version") != VERSION:
        raise ValueError("unknown packet")
    if data.get("source_sha256") != source_hash():
        raise ValueError("source changed, use the original code")
    files, summary = build(data.get("seed"))
    actual = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    if actual != set(files):
        raise ValueError("unexpected packet file set")
    for filename, body in files.items():
        if (folder / filename).read_bytes() != body.encode():
            raise ValueError(f"replay mismatch: {filename}")
    return summary
