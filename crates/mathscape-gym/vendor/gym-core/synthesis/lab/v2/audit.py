"""Sage cross-checks using ranks, matrix powers and exact rational arithmetic."""
from collections import Counter
from ..core import check, need, strict_json
from .. import affine
from . import temporal, packet


def linear(sg,A,y,c,cert):
    V = lambda v: sg.vector(sg.QQ,v)
    rank = A.rank()
    if cert["kind"]=="inconsistent":
        w = V(cert["weights"])
        need(A.augment(y.column()).rank()>rank and w*A==0 and w*y!=0,"contradiction")
        return
    x = V(cert["x"])
    need(A*x==y,"feasibility")
    if cert["kind"]=="recoverable":
        w = V(cert["weights"])
        need(A.stack(c.row()).rank()==rank and w*A==c and w*y==sg.QQ(cert["value"]),"weights")
    else:
        z = V(cert["other"])
        need(A.stack(c.row()).rank()>rank and A*z==y and c*x!=c*z,"two_states")


def sage_check(folder):
    packet.replay(folder)
    try:
        import sage.all as sg
    except ImportError as exc:
        raise RuntimeError("run with sage -python") from exc
    V = lambda v: sg.vector(sg.QQ,v)
    M = lambda v: sg.matrix(sg.QQ,v)
    counts = Counter()
    for path in sorted(folder.glob("reader/*/*.json")):
        q = strict_json(path.read_bytes())
        r = strict_json((folder/"teacher/proofs"/path.name).read_bytes())
        fact = folder/"teacher/facts"/path.name
        more = strict_json(fact.read_bytes()) if fact.exists() else {}
        check(q,r)
        src = r["proof"]["source"]
        counts[q["task"]] += 1
        if q["task"]==affine.TASK:
            L,m,b = map(sg.QQ,(q["L"],q["M"],q["B"]))
            P = M([[m/L,b/L],[0,1]])
            x = V([q["initial"],1])
            need((P**q["N"]*x)[0]==sg.QQ(src["value"]),"power")
            a = r["action"]
            v = sg.QQ(a["value"])
            ring = sg.PolynomialRing(sg.QQ,names=("n","z"))
            n,z = ring.gens()
            offset = v if a["op"]=="translate" else n*v
            nxt = v if a["op"]=="translate" else (n+1)*v
            need(L*(m/L*z+nxt)==m*(z+offset)+b,"coordinate_change")
            if more:
                need(more["values_from_0"]==[str((P**i*x)[0]) for i in range(q["N"]+1)]
                     and more["fixed_set"]==("all" if not b else "none"),"index")
            continue
        A,c = M(q["A"]),V(q["c"])
        if q["task"]==temporal.TASK:
            P = M(q["P"])
            B = A
            for k in range(len(q["y"])):
                if k:
                    B = B.stack(A*P**k)
                y = V(sum(q["y"][:k+1],[]))
                linear(sg,B,y,c,more["prefixes"][k])
            need(B==M(r["proof"]["T"]["A"]),"stack")
            linear(sg,B,y,c,src)
            if src["kind"]=="ambiguous":
                h = V(r["action"]["h"])
                need(A*h==0 and c*h!=0 and P*h==sg.QQ(r["action"]["lambda"])*h
                     and V(src["other"])-V(src["x"])==h,"permanent")
                counts["permanent"] += 1
            continue
        y = V(q["y"])
        linear(sg,A,y,c,src)
        if "T" in r["proof"]:
            U = M(r["proof"]["T"]["U"])
            need(U.is_invertible(),"inverse")
            linear(sg,U*A,U*y,c,r["proof"]["target"])
        for j,cert in enumerate(more.get("coordinates",[])):
            linear(sg,A,y,sg.identity_matrix(sg.QQ,len(c)).row(j),cert)
            counts["individual_coordinates"] += 1
    return {"backend":str(sg.version()),"grade":"computational_probe",**counts}
