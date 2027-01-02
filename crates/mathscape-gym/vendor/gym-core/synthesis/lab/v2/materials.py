"""Build exercises, check all subsidiary claims and expose only the reader tasks."""
from fractions import Fraction as Q
from random import Random

from ...domains.observation import Problem, dot, vector
from ...domains.solver import solve
from ...domains.verifier import verify
from ...discovery.linear import basis
from .. import affine, observation
from ..core import blind, check, inspect, need
from ..quality import choose
from ..view import form
from ...experiment import digest, encode
from . import temporal as time

PATH = ((1,1,0,0),(0,1,1,0),(0,0,1,1))
ENDS = (1,0,0,1)
OTHER = (1,0,1,0)


def pair_input(A,x,c,delta=0):
    y = [dot(r,x) for r in A]
    y[-1] += delta
    return Problem(A,y,c).public()


def mistakes(seed):
    rng = Random(seed)
    a = basis(4,0)
    x = rng.sample(range(1,8),4)
    delta = rng.choice([-2,-1,1,2])
    base = PATH+(OTHER,)
    start = rng.randint(2,7)
    step = rng.choice([-3,-2,2,3])
    N = rng.randint(4,8)
    return [
        ("redundancy", [pair_input(PATH+(ENDS,),x,a,d) for d in (0,delta)]),
        ("tall", [pair_input(base,x,a),pair_input(base+(ENDS,),x,a,delta)]),
        ("combination", [pair_input(PATH,x,c) for c in (ENDS,OTHER)]),
        ("index", [affine.Orbit(1,1,b,start,N).public() for b in (0,step)]),
    ]


def auxiliary(q,record):
    d,p = inspect(q)
    if d is observation:
        # Individually prove or disprove determination of each coordinate.
        evidence = []
        for j in range(len(p.c)):
            other = Problem(p.A,p.y,basis(len(p.c),j))
            cert = solve(other)
            verify(other,cert)
            evidence.append(cert)
        return {"coordinates":evidence}
    if d is affine:
        x = Q(p.initial)
        series = [str(x)]
        for _ in range(p.N):
            x = (p.M*x+p.B)/p.L
            series.append(str(x))
        need(series[-1]==record["proof"]["source"]["value"],"off_by_one")
        return {"values_from_0":series, "fixed_set":
                "one" if p.M!=p.L else ("all" if not p.B else "none")}
    evidence = []
    for k in range(len(p.y)):
        prefix = time.System(p.A,p.P,p.y[:k+1],p.c)
        s = time.independent_stack(prefix)
        cert = solve(s)
        verify(s,cert)
        evidence.append(cert)
    return {"prefixes":evidence}


def system(A,code,x,k,c):
    P = tuple(basis(len(code),"abcdefgh".index(i)) for i in code)
    p = time.System(A,P,((),)*(k+1),c)
    return time.System(A,P,time.observe(p,x),c)


def dynamic_pair(seed,k):
    A = PATH if k==1 else (PATH[0],PATH[2])
    # Match the entire observed history of the twins, not only t=0.
    rng = Random(seed+31*k)
    u,v = rng.sample(range(1,8),2)
    x = (u,u,v,u) if k==1 else (u,u,u,v)
    c = basis(4,0)
    cases = [system(A,code,x,k,c) for code in ("acbd" if k==1 else "acdb","bcda")]
    if rng.randrange(2):
        cases.reverse()
    return [p.public() for p in cases]


def quality_time(items):
    first, second = [time.parse(item["public"]) for item in items]
    need(first.P!=second.P and first.A==second.A and first.y==second.y
         and first.c==second.c, "twin_change")
    readings = sum(first.y,())
    need(len(first.c)==4 and len(first.y) in (2,3) and
         all(v.denominator==1 and abs(v)<=14 for v in readings) and
         all(v in (0,1) for p in (first,second) for r in p.A+p.P for v in r),
         "arithmetic_noise")
    sides = {}
    for item in items:
        s = item["proof"]["source"]
        prefixes = item["extra"]["prefixes"]
        need(all(cert["kind"]=="ambiguous" for cert in prefixes[:-1]),"too_early")
        need(prefixes[-1]["kind"]==s["kind"],"classification")
        if s["kind"]=="ambiguous":
            need(s["scope"]=="all_time" and item["action"]["op"]=="eigen","finite_only")
            h = vector(item["action"]["h"],4)
            need(max(map(abs,h))==1 and Q(item["action"]["lambda"])==-1,"weak_contrast")
        elif s["kind"]=="recoverable":
            w = vector(s["weights"],len(readings))
            need(sum(bool(v) for v in w)<=4 and all(abs(v)<=1 and v.denominator<=2
                                                  for v in w),"complex_weights")
        sides[s["kind"]] = item
    need(set(sides)=={"recoverable","ambiguous"},"no_flip")
    p = time.parse(sides["recoverable"]["public"])
    need(any(any(r) for r in time.observe(p,h)),"unexplained_flip")
    return {"changed":["P"],"first_recovery":len(first.y)-1,
            "peak_reading":int(max(map(abs,readings))),"state_size":4,
            "nonzero_weights":sum(bool(v) for v in w),"permanent":True}


def groups(seed):
    # Keep v1 question identifiers for replaying the reader's original work.
    batches, stats = choose(seed)
    for split, batch in batches.items():
        prefix = "Q" if split=="practice" else "B"
        pairs = [pair.sides() for pair in batch]
        order = sorted([z for pair in pairs for z in pair],
                       key=lambda item:digest(str(seed)+encode(item["public"])))
        for i,item in enumerate(order,1):
            item["id"] = f"{prefix}{i:02d}"
        for pair,items in zip(batch,pairs):
            kind = "observation" if pair.questions[0]["task"]==observation.TASK else "affine"
            yield split,kind,items,pair.metrics
    for split,prefix,pairs in (
        ("foundations","F",mistakes(seed)),
        ("dynamics","T",[("time",dynamic_pair(seed,k)) for k in (1,2)]),
    ):
        for i,(kind,questions) in enumerate(pairs):
            items = []
            for j,q in enumerate(questions):
                record = blind(q)
                check(q,record)
                items.append({"id":f"{prefix}{2*i+j+1:02d}", "public":q, **record,
                              "extra":auxiliary(q,record)})
            metrics = quality_time(items) if kind=="time" else {"focus":kind}
            yield split,kind,items,metrics


def question(kind,p):
    if kind=="index":
        return (f"计数器还没按过时显示 x₀ = {p.initial}，每按一次按钮，读数按 {affine.rule(p)} 更新。"
                f"写出按 {p.N-1} 次和 {p.N} 次的读数。哪些起始读数能让它一直保持原样？")
    if kind=="combination":
        return (observation.statement(p)+"\n\n如果分别问 a、b、c、d，每一项都能确定吗？逐项给出依据。")
    if kind in ("redundancy","tall"):
        rows = "\n".join(f"{i}. {form(r)} = {v}" for i,(r,v) in enumerate(zip(p.A,p.y),1))
        return ("四台设备的偏差 a、b、c、d 都是有理数。记录应当精确。\n\n"+rows+
                "\n\n这些记录能同时成立吗？如果可以，四台设备各自的偏差能否唯一确定？"
                "请说明最后一行带来了什么。")
    return (time if kind=="time" else affine if kind=="affine" else observation).statement(p)
