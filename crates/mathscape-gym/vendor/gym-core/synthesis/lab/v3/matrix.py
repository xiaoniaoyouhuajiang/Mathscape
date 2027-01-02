"""Small rational orbits. Search never participates in verification."""
from dataclasses import dataclass
from fractions import Fraction as Q
from itertools import combinations, product
from math import isqrt, lcm

from ...discovery.linear import point, basis
from ...domains.observation import dot, wire, rational
from ...experiment import encode
from ..core import Reject, fields, need, number

TASK = "matrix_orbit/v1"
GRAMMAR = {
    "meaning": "x_next=M x, Q entries as integers or 'p/q'. goal=basis: columns of T "
               "put M into rational Jordan form (ones ABOVE diagonal, no block ordering). "
               "metric: symmetric P>0 with P-M^t P M>0. gain: nonzero x and 1<=k<=limit "
               "with ||M^k x||² > tau ||x||² and spectral radius <1. "
               "energy: either metric with P=I or gain. Matrices as lists of ROWS.",
    "actions": [{"op":"basis","T":"matrix"}, {"op":"metric","P":"matrix"},
                {"op":"gain","x":"vector","k":"integer"}],
}


def exact(value):
    try:
        return rational(value)
    except ValueError as exc:
        raise Reject("invalid_number") from exc


def vec(xs, n, read=number):
    need(type(xs) is list and len(xs) == n, "invalid_shape")
    return tuple(map(read, xs))


def mat(rows, n, read=number):
    return vec(rows, n, lambda r: vec(r, n, read))


def rows(A):
    return list(map(wire, A))


def eye(n):
    return tuple(basis(n, j) for j in range(n))


def tr(A):
    return tuple(zip(*A))


def mv(A, x):
    return tuple(dot(r, x) for r in A)


def mul(A, B):
    return tr(mv(A, c) for c in tr(B))


def sub(A, B, scale=1):
    return tuple(tuple(x-scale*y for x,y in zip(r,s)) for r,s in zip(A,B))


def det(A):
    if len(A) == 1:
        return A[0][0]
    return sum((-1)**i * a * det(tuple(r[:i]+r[i+1:] for r in A[1:]))
               for i,a in enumerate(A[0]))


def minor(A, indices):
    return det(tuple(tuple(A[i][j] for j in indices) for i in indices))


def leading(A):
    return tuple(minor(A, range(i+1)) for i in range(len(A)))


def charpoly(M):
    n = len(M)
    return (Q(1),) + tuple((-1)**k * sum(minor(M,s) for s in combinations(range(n),k))
                           for k in range(1,n+1))


def stable(c):
    """Schur recursion, real descending coefficients. Equality fails strictly."""
    while len(c)>1:
        if abs(c[-1]) >= abs(c[0]):
            return False
        c = tuple(c[0]*x-c[-1]*y for x,y in zip(c[:-1], reversed(c)))
    return True


@dataclass(frozen=True)
class Orbit:
    M: tuple
    goal: str
    tau: Q = None
    limit: int = None

    def public(self):
        out = dict(task=TASK, field="Q", M=rows(self.M), goal=self.goal)
        if self.tau is not None:
            out.update(tau=str(self.tau), limit=self.limit)
        return out


def parse(q):
    need(type(q) is dict, "invalid_problem")
    extra = ("tau","limit") if q.get("goal") in ("gain","energy") else ()
    fields(q, "task","field","M","goal", *extra)
    need(q["task"] == TASK and q["field"] == "Q" and
         q["goal"] in ("basis","metric","energy","gain"), "invalid_problem")
    need(type(q["M"]) is list and len(q["M"]) in (2,3), "invalid_dimension")
    M = mat(q["M"],len(q["M"]))
    if extra:
        t = number(q["tau"])
        need(t>=1 and type(q["limit"]) is int and 1<=q["limit"]<=32, "invalid_threshold")
        return Orbit(M,q["goal"],t,q["limit"])
    return Orbit(M,q["goal"])


def decode(p,a):
    need(type(a) is dict, "invalid_action")
    n = len(p.M)
    op = a.get("op")
    need(op in (("metric","gain") if p.goal=="energy" else (p.goal,)), "wrong_goal")
    if op=="gain":
        fields(a,"op","x","k")
        need(type(a["k"]) is int and 1<=a["k"]<=p.limit, "invalid_step")
        return vec(a["x"],n)
    key = "T" if op=="basis" else "P"
    fields(a,"op",key)
    return mat(a[key],n)


def trace(M,x,k):
    path = [x]
    for _ in range(k):
        path.append(mv(M,path[-1]))
    return path


def construct(p,a):
    M, n = p.M, len(p.M)
    u = decode(p,a)
    if a["op"]=="basis":
        need(det(u), "singular_basis")
        J = tr(point(u,c,n) for c in tr(mul(M,u)))
        kind = "jordan" if any(J[i][i+1] for i in range(n-1)) else "diagonal"
        src = dict(kind=kind, J=rows(J), det=str(det(u)))
    elif a["op"]=="metric":
        loss = sub(u,mul(tr(M),mul(u,M)))
        src = dict(kind="contractive" if p.goal=="energy" else "lyapunov",
                   loss=rows(loss), minors=wire(leading(u)), loss_minors=wire(leading(loss)))
    else:
        need(any(u), "zero_start")
        path = trace(M,u,a["k"])
        src = dict(kind="transient", path=rows(path),
                   ratio=str(dot(path[-1],path[-1])/dot(u,u)))
    return {"source":src, "charpoly":wire(charpoly(M))}


def verify(p,a,proof):
    """Check the return to original coordinates without trusting any search output."""
    need(type(proof) is dict, "invalid_proof")
    M, n = p.M, len(p.M)
    u = decode(p,a)
    c = charpoly(M)
    src = proof.get("source")
    need(type(src) is dict, "invalid_proof")
    if a["op"]=="basis":
        need(det(u), "singular_basis")
        J = mat(src.get("J"),n,exact)
        need(mul(M,u)==mul(u,J), "basis_return")
        kind = "diagonal"
        for i,j in product(range(n),repeat=2):
            if i!=j and J[i][j]:
                need(j==i+1 and J[i][j]==1 and J[i][i]==J[j][j], "not_jordan")
                kind = "jordan"
        expected = dict(kind=kind,J=rows(J),det=str(det(u)))
    elif a["op"]=="metric":
        need(p.goal!="energy" or u==eye(n), "not_euclidean")
        need(u==tr(u), "not_symmetric")
        cols = tr(M)
        loss = tuple(tuple(u[i][j]-dot(x,mv(u,y)) for j,y in enumerate(cols))
                     for i,x in enumerate(cols))
        need(min(leading(u))>0, "not_positive")
        need(min(leading(loss))>0, "no_strict_loss")
        expected = dict(kind="contractive" if p.goal=="energy" else "lyapunov",
                        loss=rows(loss),minors=wire(leading(u)),loss_minors=wire(leading(loss)))
    else:
        need(stable(c), "not_stable")
        need(any(u), "zero_start")
        path = vec(src.get("path"),a["k"]+1,lambda v:vec(v,n,exact))
        need(path[0]==u and all(mv(M,x)==y for x,y in zip(path,path[1:])), "trajectory")
        ratio = dot(path[-1],path[-1])/dot(u,u)
        need(ratio>p.tau, "gain_too_small")
        expected = dict(kind="transient",path=rows(path),ratio=str(ratio))
    need(encode(proof)==encode(dict(source=expected,charpoly=wire(c))), "proof_mismatch")
def roots(M):
    """Rational roots become integers after clearing matrix denominators."""
    d = lcm(*(x.denominator for r in M for x in r))
    c = charpoly(tuple(tuple(d*x for x in r) for r in M))
    if len(c)==4:
        # Search is bounded. A submitted T never depends on the divisor budget.
        a = abs(int(c[-1]))
        options = {0} if not a else {s*j for i in range(1,min(isqrt(a),10000)+1)
                                      if a%i==0 for j in (i,a//i) for s in (-1,1)}
        r = next((t for t in sorted(options) if ((t+c[1])*t+c[2])*t+c[3]==0),None)
        if r is None:
            return
        yield Q(r,d)
        c = (1,c[1]+r,c[2]+r*(c[1]+r))
    b = int(c[1])
    disc = b*b-4*int(c[2])
    if disc>=0 and isqrt(disc)**2==disc:
        for s in (-1,1):
            yield Q(-b+s*isqrt(disc),2*d)


def kernel(A):
    n = len(A)
    constraints = list(A)
    for e in eye(n):
        x = point([*constraints,e],[Q(0)]*len(constraints)+[Q(1)],n)
        if x:
            yield x
            constraints.append(e)


def frame(M):
    n = len(M)
    cols = []
    for lam in sorted(set(roots(M))):
        N = sub(M,eye(n),lam)
        powers = [eye(n)]
        for _ in range(n):
            powers.append(mul(N,powers[-1]))
        for size in range(n,0,-1):
            for v in kernel(powers[size]):
                trial = cols+[mv(A,v) for A in reversed(powers[:size])]
                if len(trial)<=n and det(mul(trial,tr(trial))):
                    cols = trial
                    if len(cols)==n:
                        return tr(cols)


def metric(M):
    n = len(M)
    # Solve P - M^t P M = I in the original coordinates.
    indices = list(product(range(n),repeat=2))
    A = [[Q(i==r and j==s)-M[r][i]*M[s][j] for r,s in indices] for i,j in indices]
    z = point(A,[Q(i==j) for i,j in indices],n*n)
    if z:
        return tuple(z[i:i+n] for i in range(0,n*n,n))


def actions(p):
    M, n = p.M, len(p.M)
    if p.goal=="basis":
        T = frame(M)
        if T:
            yield dict(op="basis",T=rows(T))
        return
    if p.goal in ("metric","energy"):
        yield dict(op="metric",P=rows(eye(n)))
        if p.goal=="metric":
            P = metric(M)
            if P:
                yield dict(op="metric",P=rows(P))
            return
    if stable(charpoly(M)):
        starts = list(eye(n))
        starts.extend(x for x in product(map(Q,range(-2,3)),repeat=n)
                      if next((i for i in x if i),0)>0 and sum(map(bool,x))>1)
        for k in range(1,p.limit+1):
            for x in starts:
                yield dict(op="gain",x=wire(x),k=k)


def statement(p):
    rule = "每按一次，把当前一列数左乘下表。起点算第 0 步。\n\n" + "\n".join(
        "    [ "+"   ".join(r)+" ]" for r in rows(p.M))
    if p.goal=="basis":
        ask = ("能否挑出足够多的起点，让任意一列数都能唯一拼出，且每个起点按一下只会整体乘同一个数"
               "（各起点的倍数可不同）？若不能，找出卡在哪儿，写出按 n 次多出来的那一项。")
    elif p.goal=="metric":
        ask = ("能否给每个非零起点打一个正分，使每按一次分数必降？"
               "请写出只含平方和两两乘积的打分式，证明对所有非零起点都成立。")
    else:
        ask = (("证明每个非零起点的平方和都逐步严格变小，或" if p.goal=="energy" else "") +
               f"找一个起点，{p.limit} 步内平方和超过起点的 {p.tau} 倍，并证明继续按下去总会趋向零。")
    return rule+"\n\n"+ask


def column_text(v):
    return "（"+"，".join(wire(v))+"）"


def table_text(A):
    return "；".join("（"+"，".join(r)+"）" for r in A)


def hints(p,record):
    a, s = record["action"], record["proof"]["source"]
    cols = tr(p.M)
    if p.goal=="basis":
        t_cols = "、".join(column_text(c) for c in tr(mat(a["T"],len(p.M))))
        return ["先把最后一格设为零，只看前几格自己怎么变。",
                "只在第二格填 1，按一下，哪一格会收到额外的数？",
                f"按完得到 {column_text(cols[1])}。要让每一格只整体乘同一个倍数，第二格能随便填吗？",
                "再找另一个按完只整体缩放的起点：把最后一格设为 1，倒着往前推。",
                f"依次核对这几列起点：{t_cols}。"]
    if p.goal in ("energy","gain"):
        tail = (f"从 {column_text(vec(a['x'],len(p.M)))} 出发连按 {a['k']} 次，平方和达到起点的 {s['ratio']} 倍。"
                if a["op"]=="gain" else
                f"直接把各格的平方相加，按一次后少掉的分量依次按数表 {table_text(s['loss'])} 计算，恒为正。")
        return ["先写出按一次之后各格的平方和。",
                "只把第二格填 1、其余填 0，看第一格会收到多少？",
                f"按一次变成 {column_text(cols[1])}，再按一次继续观察第一格。",
                "把每次从后一格传到前一格的数按步数拆开，看看先涨还是直降。",
                tail]
    return ["先从各格直接平方相加试起。",
            "比较按之前与按之后的打分式，哪些格的乘积会互相牵连？",
            f"先试最后一格填 1、其余填 0。按一下变成 {column_text(cols[-1])}，原平方和降了吗？",
            "既然直接相加会先涨，不妨倒过来要求：每按一次少掉的分数，恰好等于原先各格的平方和。",
            f"按表 {table_text(a['P'])} 配出平方与两两乘积，前后相减恰好剩下 {table_text(s['loss'])}。"]


def review(pair):
    from .lessons import review as build
    return build(pair)
