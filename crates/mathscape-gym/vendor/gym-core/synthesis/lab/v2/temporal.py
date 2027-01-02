"""Finite stacks, and a separate all-time obstruction for rational dynamics."""
from dataclasses import dataclass
from fractions import Fraction as Q

from ...domains.observation import Problem, dot, vector, wire
from ...domains.solver import solve
from ...domains.verifier import verify as verify_linear, InvalidCertificate
from ...discovery.linear import basis, point, add
from ...experiment import encode
from ..core import Reject, fields, need, number
from ..view import form

TASK = "time_observation/v1"
GRAMMAR = {
    "meaning": "x[t+1]=P*x[t], y[t]=A*x[t]. Determine c*x[0] over Q. "
               "Rows ordered by time from 0, then by sensor. Integers or p/q strings.",
    "actions": [
        {"op":"weights", "vector":"one flat array w with w*[A;AP;...;AP^k]=c"},
        {"op":"eigen", "h":"array, A*h=0, c*h!=0", "lambda":"scalar with P*h=lambda*h"},
    ],
}


@dataclass(frozen=True)
class System:
    A: tuple
    P: tuple
    y: tuple
    c: tuple

    def public(self):
        return {"task":TASK, "field":"Q", "A":list(map(wire,self.A)),
                "P":list(map(wire,self.P)), "y":list(map(wire,self.y)), "c":wire(self.c)}


def parse(obj):
    fields(obj,"task","field","A","P","y","c")
    need(obj["task"]==TASK and obj["field"]=="Q", "invalid_problem")
    A,P,y,c = (obj[k] for k in ("A","P","y","c"))
    need(all(type(v) is list for v in (A,P,y,c)), "invalid_problem")
    n,m = len(c),len(A)
    need(1<=n<=8 and len(P)==n and 1<=m<=8 and 1<=len(y)<=9, "invalid_dimensions")
    def vec(v,k):
        need(type(v) is list and len(v)==k,"invalid_dimensions")
        return tuple(number(a) for a in v)
    return System(tuple(vec(r,n) for r in A),tuple(vec(r,n) for r in P),
                  tuple(vec(r,m) for r in y),vec(c,n))


def mv(M,x):
    return tuple(dot(row,x) for row in M)


def observe(p,x):
    result = []
    for _ in p.y:
        result.append(mv(p.A,x))
        x = mv(p.P,x)
    return tuple(result)


def stack(p):
    block, rows, rhs = p.A, [], []
    for reading in p.y:
        rows.extend(block)
        rhs.extend(reading)
        block = tuple(tuple(dot(r,col) for col in zip(*p.P)) for r in block)
    return Problem(rows,rhs,p.c)


def independent_stack(p):
    # Propagate each coordinate initial state, never multiply row blocks.
    cols = [sum(observe(p,basis(len(p.c),j)),()) for j in range(len(p.c))]
    return Problem(tuple(zip(*cols)),sum(p.y,()),p.c)


def actions(p):
    cert = solve(stack(p))
    if cert["kind"] != "ambiguous":
        yield {"op":"weights" if cert["kind"]=="recoverable" else "contradiction",
               "vector":cert["weights"]}
        return
    n = len(p.c)
    h = tuple(z-x for x,z in zip(vector(cert["x"],n),vector(cert["other"],n)))
    i = next(j for j,v in enumerate(h) if v)
    ratio = mv(p.P,h)[i]/h[i]
    if mv(p.P,h)==tuple(ratio*v for v in h):
        yield {"op":"eigen","h":wire(h),"lambda":str(ratio)}
    # General pose-check can also describe a finite obstruction. It is never
    # an accepted action for an all-time benchmark case.
    yield {"op":"finite","h":wire(h)}


def proposal(p,action,rows):
    op = action.get("op")
    need(op in ("weights","eigen","finite","contradiction"),"unknown_action")
    if op=="eigen":
        fields(action,"op","h","lambda")
    else:
        fields(action,"op","h" if op=="finite" else "vector")
    direction = op in ("finite","eigen")
    raw = action["h" if direction else "vector"]
    need(type(raw) is list and len(raw)==(len(p.c) if direction else rows),"invalid_vector")
    return op,tuple(number(v) for v in raw),number(action["lambda"]) if op=="eigen" else None


def construct(p,action):
    s = stack(p)
    op,v,lam = proposal(p,action,len(s.A))
    if op=="contradiction":
        cert = {"kind":"inconsistent","weights":wire(v)}
    else:
        x = point(s.A,s.y,len(s.c))
        need(x is not None,"inconsistent_input")
        if op=="weights":
            cert = {"kind":"recoverable","x":wire(x),"weights":wire(v),"value":str(dot(v,s.y))}
        else:
            cert = {"kind":"ambiguous","x":wire(x),"other":wire(add(x,Q(1),v))}
    source = dict(cert)
    if cert["kind"]=="ambiguous":
        source["scope"] = "all_time" if lam is not None else "finite"
        source["observations"] = [list(map(wire,observe(p,vector(cert[k],len(p.c)))))
                                  for k in ("x","other")]
    return {"T":s.public(),"target":cert,"source":source,
            "X":{"vector":wire(v),"lambda":None if lam is None else str(lam)}}


def verify(p,action,proof):
    fields(proof,"T","target","source","X")
    s = independent_stack(p)
    need(encode(s.public())==encode(proof["T"]),"invalid_stack")
    op,v,lam = proposal(p,action,len(s.A))
    expected = {"vector":wire(v),"lambda":None if lam is None else str(lam)}
    need(encode(proof["X"])==encode(expected),"wrong_witness")
    cert = proof["target"]
    if op=="eigen":
        need(not any(mv(p.A,v)),"visible_initially")
        need(dot(p.c,v)!=0,"target_unchanged")
        need(mv(p.P,v)==tuple(lam*a for a in v),"not_eigen")
    try:
        verify_linear(s,cert)
    except InvalidCertificate as exc:
        raise Reject("invalid_target") from exc
    source = dict(cert)
    if op in ("weights","contradiction"):
        kind = "recoverable" if op=="weights" else "inconsistent"
        need(cert["kind"]==kind and cert["weights"]==wire(v),"wrong_witness")
        if op=="weights":
            # Pull coefficients backwards through time, independently of s.A.
            back = (Q(0),)*len(p.c)
            total = Q(0)
            m = len(p.A)
            for t in reversed(range(len(p.y))):
                w = v[t*m:(t+1)*m]
                back = add(mv(tuple(zip(*p.P)),back),Q(1),mv(tuple(zip(*p.A)),w))
                total += dot(w,p.y[t])
            need(back==p.c and str(total)==cert["value"],"invalid_rebuild")
    else:
        need(cert["kind"]=="ambiguous","wrong_witness")
        x,z = (vector(cert[key],len(p.c)) for key in ("x","other"))
        need(z==add(x,Q(1),v) and dot(p.c,v)!=0,"wrong_witness")
        need(observe(p,x)==observe(p,z)==p.y,"observations_differ")
        source["observations"] = [list(map(wire,p.y)) for _ in range(2)]
        source["scope"] = "all_time" if op=="eigen" else "finite"
    need(encode(source)==encode(proof["source"]),"invalid_rebuild")


def state(x):
    return "（"+"，".join(wire(x))+"）"


def statement(p):
    initial = "、".join(form(r) for r in p.A)
    law = state([form(r) for r in p.P])
    readings = "，".join(f"第 {i} 轮 {state(y)}" for i,y in enumerate(p.y))
    return (f"装置的起始状态是 {state('abcdefgh'[:len(p.c)])}，每个数都可以是任意有理数。"
            f"每按一次按钮，所有位置同时按当前值更新成 {law}。"
            f"每轮按顺序读取 {initial}，没有误差。\n\n{readings}。\n\n"
            f"这些读数能确定最初的 {form(p.c)} 吗？如果还不能，以后继续读能否保证确定？请说明理由。")


def hints(p,record):
    return [f"你要找的是最初的 {form(p.c)}。第 0 轮发生在什么时候？",
            f"更新后排成 {state([form(row) for row in p.P])}。仪器第一对现在读的是原来哪两个位置？",
            f"把第一次更新后的 {form(p.A[0])} 用最初的字母写出来。",
            "让两个起点在第一轮前读起来一样。按一次按钮，它们之间的差怎样移动？",
            f"把每轮读数都写成原来几个数的和。到第 {len(p.y)-1} 轮，试着只留下两倍的 a。"
            "如果不行，试试两组起点相差 (−1,1,−1,1) 会怎样。"]


def review(pair):
    from .lessons import time_review
    return time_review(pair)
