"""Blind handoff. The entire batch must bind before any proposal is judged."""
from collections import Counter
from itertools import product
from random import Random

from ...domains.observation import Problem, dot
from ...discovery.linear import basis
from ...experiment import digest, encode
from .. import affine, observation
from ..core import fields, need, strict_json, Reject
from ..evaluation import pool
from ..proposer import judge, RESPONSE_LIMIT
from ..quality import random_row
from . import temporal
from .materials import PATH, system
from .packet import dump

K = 3
DOMAINS = {d.TASK:d for d in (observation,affine,temporal)}
FORMAT = {"invalid_fields","invalid_steps","invalid_row","invalid_action","invalid_vector",
          "invalid_number","unknown_action","invalid_count","invalid_envelope","invalid_json",
          "duplicate_key","nonfinite","oversize","invalid_raw"}


def corpus():
    # Frozen sample indices from a distinct candidate stream. No oracle or
    # teacher files are read to export or reconstruct request fingerprints.
    rng = Random(424761)
    for i in range(60):
        n = 4+i%2
        A = [random_row(rng,n,3 if j<2 else 2) for j in range(n)]
        if len(set(A))!=n or not all(map(any,zip(*A))):
            continue
        x = rng.sample(range(-4,11),n)
        if i in (1,2,3,4,5,55,59):
            yield Problem(A,[dot(r,x) for r in A],basis(n,i%n)).public()
    for args in [(2,6,5,2,6),(3,3,-6,5,9),(2,-3,4,1,5),(1,1,0,4,6),
                 (3,6,-9,-2,7),(1,-1,5,2,7),(2,2,7,-3,8)]:
        yield affine.Orbit(*args).public()
    for A,code,k,j in [(PATH,"bacd",1,2),(PATH,"dabc",1,1),
                       (PATH[::2],"acdb",2,3),(PATH[::2],"bcda",2,0),
                       (PATH,"acbd",1,1),(PATH,"cdab",2,2),
                       (PATH[::2],"bcad",2,1)]:
        yield system(A,code,rng.sample(range(-3,9),4),k,basis(4,j)).public()


def export():
    items = []
    for i,public in enumerate(sorted(corpus(),key=lambda obj:digest(encode(obj))),1):
        d = DOMAINS[public["task"]]
        grammar = {**d.GRAMMAR,"top_k":K,
                   "output":"One JSON object with case_id, request_sha256 and candidates "
                            "(1 to 3 ranked action objects). No additional keys or prose."}
        if d is temporal:
            grammar["meaning"] += " k=len(y)-1. w and h are flat arrays."
        if d is observation:
            # Compare the ability to propose the representation change itself.
            grammar["actions"] = [d.GRAMMAR["actions"][0]]
        item = {"case_id":f"C{i:02d}", "task":d.TASK,"public":public,"grammar":grammar}
        items.append(dict(item,request_sha256=digest(encode(item))))
    need(len(items)==21,"case_count")
    return {"instructions":'Return only {"responses":[...]} as JSON. Include exactly one '
            'object per case. Copy case_id and request_sha256 exactly. Use only the listed '
            'actions. Q denotes rationals. No markdown, explanations or code.',
            "requests":items}


def save(path):
    document = export()
    with path.open("xb") as out:
        out.write(dump(document).encode())
    return {"count":len(document["requests"]), "batch_sha256":digest(encode(document["requests"]))}


def bind(data, requests):
    fields(data,"responses")
    rows = data["responses"]
    need(type(rows) is list, "invalid_responses")
    expected = {r["case_id"]:r["request_sha256"] for r in requests}
    bound = {}
    for row in rows:
        need(type(row) is dict and type(row.get("case_id")) is str,"missing_case_id")
        cid = row["case_id"]
        need(cid in expected, "unknown_case")
        need(cid not in bound,f"duplicate_case {cid}")
        need(row.get("request_sha256")==expected[cid], f"fingerprint_mismatch {cid}")
        bound[cid] = row
    missing = sorted(set(expected)-set(bound))
    need(not missing, "missing_cases "+",".join(missing))
    return bound


def unpack(row):
    keys = set(row)-{"case_id","request_sha256"}
    if keys=={"raw"}:
        need(type(row["raw"]) is str,"invalid_raw")
        try:
            need(len(row["raw"].encode())<=RESPONSE_LIMIT,"oversize")
        except UnicodeError as exc:
            raise Reject("invalid_raw") from exc
        data = strict_json(row["raw"])
        need(type(data) is dict and set(data)=={"candidates"},"invalid_envelope")
        items = data["candidates"]
    else:
        need(keys=={"candidates"},"invalid_envelope")
        items = row["candidates"]
    need(type(items) is list and 1<=len(items)<=K,"invalid_count")
    return items


def adjudicate(request,action):
    allowed = {a["op"] for a in request["grammar"]["actions"]}
    if type(action) is not dict:
        return "invalid_action"
    if type(action.get("op")) is not str or action["op"] not in allowed:
        return "unknown_action"
    return judge(request["public"],action)["status"]


def baseline(q):
    if q["task"] != temporal.TASK:
        return pool(q)[:K]
    p = temporal.parse(q)
    # Try a triangle through the requested coordinate. Then two signed
    # directions using just time 0. No rank oracle or reference certificate.
    n = len(p.c)
    rows = temporal.stack(p).A
    target = next(i for i,v in enumerate(p.c) if v)
    options = []
    first = next((j for j,r in enumerate(rows) if r[target]),None)
    if first is not None:
        second = next((j for j,r in enumerate(rows)
                       if r[target] and r!=rows[first]),None)
        if second is not None:
            w = [0]*len(rows)
            w[first] = w[second] = "1/2"
            remaining = tuple(u+v-2*z for u,v,z in zip(rows[first],rows[second],p.c))
            if remaining in rows:
                w[rows.index(remaining)] = "-1/2"
            options.append({"op":"weights","vector":w})
    for tail in product((-1,1),repeat=n-1):
        h = (1,)+tail
        if not any(temporal.mv(p.A,h)):
            options.extend({"op":"eigen","h":list(h),"lambda":lam} for lam in (-1,1))
            break
    return options[:K]


def summarize(rows):
    n = len(rows)
    math_errors, syntax_errors = Counter(),Counter()
    for row in rows:
        for reason in ([row["envelope_error"]] if row["envelope_error"] else row["proposed"]):
            if reason != "accepted":
                (syntax_errors if reason in FORMAT else math_errors)[reason]+=1
    invalid = sum(r["format_error"] for r in rows)
    result = {"cases":n,"format_error_cases":invalid,"format_error_rate":round(invalid/n,4),
              "format_reasons":dict(syntax_errors),"math_rejections":dict(math_errors)}
    for key in ("proposed","baseline","matched"):
        first = sum(r[key][:1]==["accepted"] for r in rows)
        solved = sum("accepted" in r[key] for r in rows)
        result[key] = {"top1":first,"top1_rate":round(first/n,4),"top_k":solved,
                       "coverage":round(solved/n,4),"slots":sum(len(r[key]) for r in rows)}
    return result


def benchmark(data,origin):
    need(type(origin) is str and 1<=len(origin.strip())<=100,"invalid_origin")
    requests = export()["requests"]
    bound = bind(data,requests)
    rows = []
    for req in requests:
        cid = req["case_id"]
        error = None
        try:
            items = unpack(bound[cid])
        except Reject as exc:
            error,items = str(exc),[]
        proposals = [adjudicate(req,a) for a in items]
        base = [adjudicate(req,a) for a in baseline(req["public"])]
        mixed = proposals[:K-1]
        if "accepted" not in mixed:
            mixed = mixed+base[:K-len(mixed)]
        rows.append({"case_id":cid,"task":req["task"],"request_sha256":req["request_sha256"],
                     "envelope_error":error,"format_error":bool(error or FORMAT.intersection(proposals)),
                     "proposed":proposals,"baseline":base,"matched":mixed})
    metrics = {task:summarize([r for r in rows if r["task"]==task]) for task in DOMAINS}
    metrics["all"] = summarize(rows)
    return {"origin":origin,"batch_sha256":digest(encode(requests)),"top_k":K,
            "metrics":metrics,"cases":rows}
