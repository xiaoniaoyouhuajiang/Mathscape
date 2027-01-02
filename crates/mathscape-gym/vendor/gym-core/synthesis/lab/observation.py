"""Bridge to discovery-v1. Check source and destination even for model actions."""
from fractions import Fraction as Q

from ..domains.observation import TASK, Problem, dot, vector, wire
from ..domains.verifier import verify as verify_source, InvalidCertificate
from ..discovery.linear import point, perturb, combination
from ..discovery.search import witness
from ..discovery.transport import candidates, columns, local, transport, propagate, rebuild, describe
from ..experiment import encode
from .view import form, linear
from .core import Reject, fields, need, number

GRAMMAR = {
    "meaning": "A x=y over rationals. Determine c*x. Integers or p/q strings, no floats.",
    "actions": [
        {"op": "rows", "steps": "0..2 [i,j,q] operations, zero-based i!=j, q!=0. "
         "Row i += q*row j. Finish with <=2 nonzeros per row."},
        {"op": "combine", "vector": "array w, w*A=c"},
        {"op": "perturb", "vector": "array h, A*h=0, c*h nonzero"},
    ],
}


def parse(obj):
    try:
        p = Problem.parse(obj)
    except ValueError as exc:
        raise Reject("invalid_problem") from exc
    need(len(p.c) <= 16 and len(p.A) <= 24, "invalid_problem")
    return p


def actions(p):
    for rows, ops in candidates(p.A, depth=2, limit=96):
        if local(rows):
            yield {"op": "rows", "steps": ops}
    # General changed premises may be contradictory or outside the graph grammar.
    from ..domains.solver import solve
    cert = solve(p)
    if cert["kind"] == "inconsistent":
        yield {"op":"contradiction", "vector":cert["weights"]}
    else:
        yield {"op":"combine" if cert["kind"]=="recoverable" else "perturb",
               "vector":witness(p,cert)["vector"]}


def mapping(p, action):
    fields(action, "op", "steps")
    ops = action["steps"]
    need(type(ops) is list and len(ops) <= 4, "invalid_steps")
    for op in ops:
        need(type(op) is list and len(op) == 3, "invalid_steps")
        i, j, q = op
        need(type(i) is type(j) is int and i != j and min(i,j) >= 0
             and max(i,j) < len(p.A) and number(q), "invalid_row")
    try:
        return transport(p, ops)
    except ValueError as exc:
        raise Reject("still_dense") from exc


def candidate_vector(p, action):
    fields(action, "op", "vector")
    need(action["op"] in ("combine", "perturb"), "unknown_action")
    size = len(p.A) if action["op"] == "combine" else len(p.c)
    v = action["vector"]
    need(type(v) is list and len(v) == size, "invalid_vector")
    return tuple(map(number, v))


def construct(p, action):
    if action.get("op") == "contradiction":
        fields(action,"op","vector")
        source = {"kind":"inconsistent","weights":action["vector"]}
        checked(p, source, "wrong_witness")
        return {"X":witness(p,source),"source":source}
    if action.get("op") == "rows":
        target, U = mapping(p, action)
        try:
            cert, steps = propagate(target)
        except ValueError as exc:
            raise Reject("inconsistent_input") from exc
        try:
            source = rebuild(p, target, U, cert)
        except InvalidCertificate as exc:
            raise Reject("invalid_rebuild") from exc
        return {"T": describe(target, U), "steps": steps, "target": cert,
                "X": witness(p, source), "source": source}
    v = candidate_vector(p, action)
    x = point(p.A, p.y, len(p.c))
    need(x is not None, "inconsistent_input")
    source = (combination(p, x, v) if action["op"] == "combine" else perturb(p, x, v))
    return {"X": witness(p, source), "source": source}


def checked(p, cert, code):
    try:
        verify_source(p, cert)
    except InvalidCertificate as exc:
        raise Reject(code) from exc


def verify(p, action, proof):
    if action.get("op") == "contradiction":
        fields(action,"op","vector")
        fields(proof,"X","source")
        cert = {"kind":"inconsistent","weights":action["vector"]}
        checked(p,cert,"wrong_witness")
        need(encode(proof)==encode({"X":witness(p,cert),"source":cert}),"invalid_rebuild")
        return
    if action.get("op") == "rows":
        fields(proof, "T", "steps", "target", "source", "X")
        target, U = mapping(p, action)
        need(encode(proof["T"]) == encode(describe(target, U)), "invalid_transport")
        cert = proof["target"]
        checked(target, cert, "invalid_target")
        actual, trace = propagate(target)
        need(cert == actual and encode(proof["steps"]) == encode(trace), "invalid_target")
        # Rebuild via elementary operations in reverse, independently of U^T.
        rebuilt = dict(cert)
        if cert["kind"] == "recoverable":
            w = list(vector(cert["weights"], len(U)))
            for i, j, q in reversed(action["steps"]):
                w[j] += number(q) * w[i]
            rebuilt["weights"] = wire(w)
        need(proof["source"] == rebuilt, "invalid_rebuild")
    else:
        fields(proof, "source", "X")
        v = candidate_vector(p, action)
        need((action["op"] == "combine" and
              tuple(dot(v, col) for col in zip(*p.A)) == p.c) or
             (action["op"] == "perturb" and not any(p.observe(v)) and dot(v,p.c)),
             "wrong_witness")
        need(isinstance(proof["X"], dict) and proof["X"].get("vector") == wire(v),
             "wrong_witness")
    source = proof["source"]
    checked(p, source, "invalid_rebuild")
    need(encode(witness(p, source)) == encode(proof["X"]), "wrong_witness")
    if action["op"] != "rows":
        need(proof["X"]["type"] == ("weights" if action["op"] == "combine" else "perturbation"),
             "wrong_witness")


def statement(p):
    lines = ["各通道有一个固定偏差，可以是任意有理数。仪器按下面的式子精确报告读数。", ""]
    lines += [f"{i}. {form(r)} = {y}" for i,(r,y) in enumerate(zip(p.A,p.y),1)]
    lines += ["", f"这些记录能唯一确定 {form(p.c)} 吗？若能，请算出来。请给出可以核对的理由。"]
    return "\n".join(lines)


def move(op):
    i,j,v = op
    sign = "减去" if Q(v)<0 else "加上"
    scale = "" if abs(Q(v))==1 else f"的 {abs(Q(v))} 倍"
    return f"用第 {i+1} 行{sign}第 {j+1} 行{scale}，结果放回第 {i+1} 行"


def hints(p, record):
    op = record["action"]["steps"][0]
    i, j, _ = op
    left, right = form(p.A[i]), form(p.A[j])
    dst,_ = transport(p,[op])
    return [f"只要求 {form(p.c)}。你想先动哪一行？",
            f"观察 {left} 和其余各行。哪几个量经常一起出现？",
            f"把 {left} 和 {right} 并排看。你能让前一个式子只剩两个量吗？",
            f"{move(op)}。左右两边都要做，保留第 {j+1} 行。再看每一行涉及几个量。",
            f"新的一行是 {form(dst.A[i])} = {dst.y[i]}。若 a 变化了 t，沿着每对量传下去。最后一行允许 t 任意取吗？"]


def common_forms(p):
    # The first n-1 transformed edges are a tree. Get the actual affine forms
    # on that tree, without looking at the final reading.
    tree = Problem(p.A[:-1],p.y[:-1],p.c)
    _, log = propagate(tree)
    slopes, offsets = [Q(0)]*len(p.c), [Q(0)]*len(p.c)
    for step in log:
        if step["rule"] == "parameter":
            slopes[step["vertex"]] = Q(1)
        elif step["rule"] == "propagate":
            i = step["to"]
            slopes[i] = Q(step["slope"])
            offsets[i] = dot(vector(step["weights"],len(tree.y)),tree.y)
    need(tree.observe(offsets)==tree.y and all(slopes) and not any(tree.observe(slopes)),
         "bad_explanation")
    return slopes, offsets


def diagram(sides):
    lines = ["", "```mermaid", "flowchart LR"]
    for item in sides:
        qid = item["id"]
        rows = item["proof"]["T"]["constraints"]
        lines.append(f'  subgraph {qid}["{qid}"]')
        for i, row in enumerate(rows):
            u,v = [chr(97+j) for j in row["vertices"]]
            edge = "===" if i+1==len(rows) else "---"
            relation = "差" if row["coefficients"][0]!=row["coefficients"][1] else "和"
            lines.append(f'    {qid}{u}(("{u}")) {edge}|"第{i+1}行 · {relation}"| {qid}{v}(("{v}"))')
        lines.append("  end")
    lines += ["```", "", "粗线是最后一条观测。和或差指约束的类型，正负方向和数值见下表。", ""]
    return "\n".join(lines)


def review(pair):
    yes, no = sorted(pair, key=lambda item: item["proof"]["source"]["kind"] != "recoverable")
    p, q = [parse(item["public"]) for item in (yes,no)]
    ops = yes["action"]["steps"]
    i,j,k = ops[0]
    dst,_ = transport(p,ops)
    yr, nr = yes["id"],no["id"]
    h, x = common_forms(dst)
    a, b = dot(p.A[-1],h), dot(p.A[-1],x)
    f, g = dot(q.A[-1],h), dot(q.A[-1],x)
    need(a != 0 and f==0 and g==q.y[-1], "bad_contrast")
    t = (p.y[-1]-b)/a
    target = dot(p.c,h)
    initial = dot(p.c,x)
    value = target*t+initial
    need(str(value)==yes["proof"]["source"]["value"] and target, "bad_rebuild")
    forms = "，".join(f"{chr(97+l)} = {linear(s,'t',u)}" for l,(s,u) in enumerate(zip(h,x)))
    edges = "\n".join(f"| 第 {l} 行 | {form(r)} = {y} |"
                      for l,(r,y) in enumerate(zip(dst.A[:-1],dst.y[:-1]),1))
    before = set(columns(p.A[i]))
    cancelled = "、".join(chr(97+u) for u in sorted(before-set(columns(dst.A[i]))))
    edge = next(k for k,r in enumerate(dst.A[:-1]) if r[0])
    neighbor = next(u for u in columns(dst.A[edge]) if u != 0)
    first = f"{chr(97+neighbor)} = {linear(h[neighbor],'t',x[neighbor])}"
    def state(d):
        return "（"+"，".join(str(v+s*d) for s,v in zip(h,x))+"）"
    return f"""### 哪一条连线真正钉住了答案？　{yr} 与 {nr}

**R　先看原式。** 两题都要找 {form(p.c)}。第 {i+1} 行的 {form(p.A[i])} 同时牵涉三个量，沿一条线追踪变化会卡在这里。

**T　把三元式换成一条边。** 想消掉 {cancelled}，先看第 {j+1} 行的 {form(p.A[j])}。{move(ops[0])}。新读数为 {p.y[i]} + ({k}) × ({p.y[j]}) = {dst.y[i]}。第 {j+1} 行仍在，反向操作就能恢复原式。

**换完后的图。** 每个字母是一个点。下表每行是一条边，符号决定相邻两点怎样一起变化。

{diagram(pair)}
| 边来自哪一行 | 两端满足的关系 |
|---|---|
{edges}
| {yr} 最后一条边 | {form(p.A[-1])} = {p.y[-1]} |
| {nr} 最后一条边 | {form(q.A[-1])} = {q.y[-1]} |

**X　先留一个可以变化的数。** 暂时盖住最后一行。取 a = t。比如从 {form(dst.A[edge])} = {dst.y[edge]} 就能推出 {first}。沿共同的边逐个求另一个端点，得到

{forms}。

**D　把两条边分别接回去。** {yr} 要求 {linear(a,'t',b)} = {p.y[-1]}，所以 t = {t}。{nr} 只要求 {linear(f,'t',g)} = {q.y[-1]}，t 抵消了。这里取任意有理数都成立。

**回到原题。** 目标 {form(p.c)} = {linear(target,'t',initial)}。因此 {yr} 的读数唯一，是 **{value}**。{nr} 中取 t = 0 和 1，按字母顺序得到 {state(0)} 和 {state(1)}。把这两组数代入原观测，读数完全相同，目标却分别为 **{initial} 和 {initial+target}**。

**为什么只换一行就翻盘？** 让 t 增加 1，所有通道的改变量为（{'，'.join(wire(h))}）。{nr} 最后一行的变化为 0，{yr} 那一行却要变化 {a}。后者不允许两组状态混在一起。

**留给你改一道。** 除了上面两条边，你能找出另一条测量把 t 定下来吗？
"""
