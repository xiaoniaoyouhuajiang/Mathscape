"""Build a deterministic reader packet and a separate, auditable teacher record."""
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path

from .domains.graph_route import graph_route
from .domains.observation import Problem, dot, rational, wire
from .domains.pairs import canonical, endpoints, graphs, hints, sample, statement
from .domains.solver import solve
from .domains.verifier import verify

VERSION = "pair-observation/v1"
# Hold out both four-edge topologies, independent of readings and seed.
SPLITS = ("practice", "holdout")


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def digest(text):
    return sha256(text.encode("utf-8")).hexdigest()


def source_hash():
    root = Path(__file__).parent
    paths = sorted([*root.glob("*.py"), *root.glob("domains/*.py")])
    return digest(encode({p.relative_to(root).as_posix(): digest(p.read_text("utf-8"))
                          for p in paths}))


def traceback(steps, count):
    """Return the used steps and sufficient inputs of this route (not a minimum)."""
    known = {f"m{k}" for k in range(count)}
    for step in steps:
        if step["output"] in known or not set(step["inputs"]) <= known:
            raise ValueError("duplicate output or unbound premise")
        known.add(step["output"])
    if "target" not in known:
        raise ValueError("missing conclusion")
    needed = {"target"}
    for step in reversed(steps):
        if step["output"] in needed:
            needed.update(step["inputs"])
    return {"steps": [s for s in steps if s["output"] in needed],
            "readings": [k for k in range(count) if f"m{k}" in needed]}


def solve_public(obj):
    # Round-trip only the whitelisted mathematical task. No generator arguments.
    p = Problem.parse(obj)
    direct = solve(p)
    verify(p, direct)
    if direct["kind"] == "inconsistent":
        raise ValueError("sampler produced mutually inconsistent observations")
    alternative, steps = graph_route(p)
    verify(p, alternative)
    if direct["kind"] != alternative["kind"]:
        raise ValueError("incompatible witnesses")
    return direct, alternative, traceback(steps, len(p.A))


def catalog(seed):
    for edges in graphs():
        for task, latent in sample(seed, edges):
            public = task.public()
            direct, other, trace = solve_public(public)
            yield {
                "problem": public, "kind": direct["kind"],
                "construction": {"latent": wire(latent)},
                "structure": canonical(edges, endpoints(task.c)),
                "split": "holdout" if len(edges) == 4 else "practice",
                "certificates": {"elimination": direct, "graph": other},
                "trace": trace,
            }


def explanation(p, cert):
    if cert["kind"] == "recoverable":
        rows = [(str(i), w) for i, w in enumerate(cert["weights"], 1) if rational(w)]
        expression = " + ".join(f"({w})×第{i}条" for i, w in rows)
        return (f"能确定。按题面顺序用 {expression}，得到 {cert['value']}。"
                "把同一组系数作用到原式左边，即可检查恰好剩下目标。")
    x, z = [[rational(t) for t in cert[k]] for k in ("x", "other")]
    return (f"不能确定。按 a、b、c、d 排列，({', '.join(wire(x))}) 与 "
            f"({', '.join(wire(z))}) 都满足已有读数，目标分别为 "
            f"{dot(p.c, x)} 与 {dot(p.c, z)}。")


def graph_explanation(p):
    # Render the graph solver's propagation, including steps pruned for a given target.
    _, steps = graph_route(p)
    signs = {s["output"]: s["sign"] for s in steps if "sign" in s}
    closing = next((s for s in steps if s["rule"] == "fix_root"), None)
    if closing:
        a, b = ["abcd"[int(v[1:])] for v in closing["inputs"][:2]]
        return (f"沿边传播后，{a} 和 {b} 的变化量相同，但它们的和固定，"
                "所以二者都只能变化 0。所有顶点连通，因此整个状态唯一。")

    def change(sign, amount):
        names = [name for i, name in enumerate("abcd") if signs[f"v{i}"] == sign]
        return "、".join(names) + (" 各变动 " if len(names) > 1 else " 变动 ") + amount

    k = sum(signs[f"v{i}"] for i in endpoints(p.c))
    effect = "相互抵消" if not k else f"合计为 {k}t，可随 t 改变"
    return (f"{change(1, 't')}，{change(-1, '−t')}，恰好覆盖所有可能的变化。"
            f"目标两端的变化{effect}。")


def build(seed):
    if type(seed) is not int:
        raise ValueError("seed must be an integer")
    records = list(catalog(seed))
    groups = defaultdict(list)
    for i, record in enumerate(records):
        groups[record["structure"]].append(i)

    def order(index):
        return digest(f"{seed}/{index}")

    def preference(i):
        return tuple(records[i]["problem"]["c"]) in used_targets, order(i)

    representatives = []
    used_targets = set()
    for key in sorted(groups, key=order):
        indices = groups[key]
        if len({(records[i]["split"], records[i]["kind"]) for i in indices}) != 1:
            raise ValueError("inconsistent structural class")
        i = min(indices, key=preference)
        used_targets.add(tuple(records[i]["problem"]["c"]))
        representatives.append(i)

    files = {}
    teacher = ["# 试教材料 · 仅供核对", "",
               "先保留第一稿，记录谁先说出关键动作。提示按需单条给出。"
               "以下两条路线都是参考答案，其他满足条件的证明同样有效。", ""]
    selected = {}
    for split in SPLITS:
        sheet = ["# 四个通道", "", "每题相互独立。请写下你的判断、理由和一次检验。", ""]
        for i in sorted(representatives, key=order):
            entry = records[i]
            if entry["split"] != split:
                continue
            qid = f"Q{len(selected)+1:02d}"
            selected[qid] = {"line": i+1, "structure": entry["structure"], "split": split}
            entry["reader_id"] = qid
            p = Problem.parse(entry["problem"])
            sheet.extend([f"## {qid}", "", statement(p), ""])
            files[f"reader/{split}/{qid}.json"] = encode(p.public()) + "\n"
            for route, cert in entry["certificates"].items():
                files[f"teacher/{qid}.{route}.json"] = encode(cert) + "\n"
            teacher.extend([f"## {qid} · {split}", "", statement(p), "",
                            "### 可选提示", ""])
            teacher.extend(f"- H{j}　{s}" for j, s in enumerate(hints(p)))
            teacher.extend(["", "### 参考解", "",
                            explanation(p, entry["certificates"]["elimination"]), "",
                            "图解时将每个未知量放在一个顶点。两组可能的状态之差沿每条边变号。"
                            + graph_explanation(p), "",
                            "回到原题后，可请读者设计另一组测量，让原来的判断翻转，并提供证据。", ""])
        files[f"reader/{split}/sheet.md"] = "\n".join(sheet)
    files["teacher/guide.md"] = "\n".join(teacher)
    files["teacher/catalog.jsonl"] = "".join(encode(e) + "\n" for e in records)
    summary = {"connected_graphs": sum(1 for _ in graphs()),
               "eligible_graphs": len({encode(e["problem"]["A"]) for e in records}),
               "instances": len(records),
               "classes": len(groups), "kinds": dict(Counter(e["kind"] for e in records)),
               "splits": dict(Counter(e["split"] for e in selected.values()))}
    manifest = {"version": VERSION, "seed": seed, "source_sha256": source_hash(),
                "summary": summary, "selected": selected,
                "files": {k: digest(v) for k, v in files.items()}}
    files["manifest.json"] = json.dumps(manifest, ensure_ascii=False, sort_keys=True,
                                        indent=2) + "\n"
    return files, summary


def save(folder, seed):
    files, summary = build(seed)
    folder.mkdir(parents=True, exist_ok=False)
    # Manifest last. A partial run cannot be mistaken for a completed packet.
    for name, content in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as stream:
            stream.write(content.encode("utf-8"))
    return summary


def replay(folder):
    manifest = json.loads((folder / "manifest.json").read_bytes())
    if not isinstance(manifest, dict) or manifest.get("version") != VERSION:
        raise ValueError("unsupported manifest")
    if manifest.get("source_sha256") != source_hash():
        raise ValueError("generator source changed; use the matching version")
    expected, summary = build(manifest.get("seed"))
    actual = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    if actual != set(expected):
        raise ValueError(f"packet file set changed: {sorted(actual ^ set(expected))}")
    for name, content in expected.items():
        path = folder / name
        if path.read_bytes() != content.encode("utf-8"):
            raise ValueError(f"replay mismatch: {name}")
    return summary
