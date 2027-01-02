"""Optional SageMath cross-check after standard-library replay."""
from pathlib import Path
from collections import Counter

from . import affine
from .core import check, need, strict_json
from .packet import replay


def sage_check(folder: Path):
    replay(folder)
    try:
        import sage.all as sg
    except ImportError as exc:
        raise RuntimeError("run this command with sage -python") from exc
    totals = Counter()
    for file in sorted(folder.glob("reader/*/*.json")):
        q = strict_json(file.read_bytes())
        record = strict_json((folder/"teacher"/"proofs"/file.name).read_bytes())
        check(q, record)
        proof = record["proof"]
        source = proof["source"]
        if q["task"] == affine.TASK:
            # Polynomial identity in target coordinate and time.
            ring = sg.PolynomialRing(sg.QQ, names=("y","n"))
            y,n = ring.gens()
            v = sg.QQ(record["action"]["value"])
            correction = v if record["action"]["op"]=="translate" else n*v
            after = v if record["action"]["op"]=="translate" else (n+1)*v
            ratio = sg.QQ(proof["target"]["ratio"])
            need(q["L"]*(ratio*y+after) == q["M"]*(y+correction)+q["B"], "conjugacy")
            P = sg.matrix(sg.QQ, [[sg.QQ(q["M"])/q["L"], sg.QQ(q["B"])/q["L"]],[0,1]])
            value = (P**q["N"] * sg.vector(sg.QQ,[q["initial"],1]))[0]
            need(value == sg.QQ(source["value"]),"matrix_power")
            totals["affine"] += 1
        else:
            A = sg.matrix(sg.QQ,q["A"])
            y = sg.vector(sg.QQ,q["y"])
            c = sg.vector(sg.QQ,q["c"])
            U = sg.matrix(sg.QQ,proof["T"]["U"])
            need(U.is_invertible() and A.rank()==A.augment(y.column()).rank(),"rank")
            B = U*A
            for k,edge in enumerate(proof["T"]["constraints"]):
                row = sg.vector(sg.QQ,A.ncols())
                for i,w in zip(edge["vertices"],edge["coefficients"]):
                    row[i] = sg.QQ(w)
                need(B.row(k)==row and (U*y)[k]==sg.QQ(edge["rhs"]),"edge")
            if source["kind"]=="recoverable":
                mu = sg.vector(sg.QQ,proof["target"]["weights"])
                w = sg.vector(sg.QQ,source["weights"])
                need(U.transpose()*mu==w and w*A==c and w*y==sg.QQ(source["value"]),"weights")
            else:
                h = sg.vector(sg.QQ,proof["X"]["vector"])
                need(A*h==0 and c*h!=0, "perturbation")
            totals[source["kind"]] += 1
    return {"backend":str(sg.version()), "grade":"computational_probe", **totals}
