"""Direct, proposal-free check of a learner's prediction and optional witness."""
from ...domains.observation import Problem, dot, vector
from ...domains.solver import solve
from ...domains.verifier import verify
from .. import affine, observation
from ..core import blind, check, inspect, need
from . import temporal


def check_prediction(public, prediction, supplied=None):
    need(prediction in ("recoverable","ambiguous","inconsistent"),"invalid_prediction")
    task = public.get("task") if isinstance(public,dict) else None
    if task == observation.TASK:
        linear = Problem.parse(public)
        cert = solve(linear)
        verify(linear,cert)
        actual, evidence = cert["kind"], cert
        c = linear.c
    else:
        d,p = inspect(public)
        evidence = blind(public)
        check(public,evidence)
        cert = evidence["proof"]["source"]
        actual = "recoverable" if d.TASK==affine.TASK else cert["kind"]
        linear = temporal.independent_stack(p) if d.TASK==temporal.TASK else None
        c = linear.c if linear else ()
    hit = actual==prediction
    info = {"prediction":prediction,"actual":actual,"hit":hit,"evidence":evidence}
    if actual=="ambiguous":
        values = [str(dot(c,vector(cert[k],len(c)))) for k in ("x","other")]
        info["target_values"] = values
        text = f"两组初值满足相同记录，目标值分别为 {values[0]} 和 {values[1]}。"
        if "scope" in cert:
            text += ("已验证变化方向一直不可见。" if cert["scope"]=="all_time"
                     else "这只证实给定轮数不够，未断言以后也无法确定。")
    elif actual=="inconsistent":
        rhs = dot(vector(cert["weights"],len(linear.y)),linear.y)
        text = f"按证据中的权重把等式相加，左边抵消，右边却是 {rhs}，无法同时成立。"
    elif task==affine.TASK:
        text = f"从第 0 项开始更新 {cert['N']} 次，得到 {cert['value']}。"
    else:
        text = f"按权重组合所有观测，左边恰好是目标，右边为 {cert['value']}。证据也给出了一组可行值。"
    info["feedback"] = ("预测命中。" if hit else "预测与证据不符。") + text
    if supplied is not None:
        try:
            if type(supplied) is dict and "kind" in supplied and linear is not None:
                verify(linear,supplied)
                need(supplied["kind"]==actual,"wrong_kind")
                scope = "given_readings"
            else:
                check(public,supplied)
                source = supplied["proof"]["source"]
                need(source.get("kind","recoverable")==actual,"wrong_kind")
                scope = source.get("scope","given_problem")
            info["witness"] = {"valid":True,"supports_prediction":hit,"scope":scope}
        except ValueError as exc:
            info["witness"] = {"valid":False,"reason":str(exc)}
    return info
