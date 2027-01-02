"""Extend pose-check to B1 (duality_farkas/v1) and B2 (inequality_tightness/v1)."""
from fractions import Fraction as Q

from ..core import blind, check, need
from ..v3 import pose as v3_pose
from . import farkas, inequality as ineq

B1_KINDS = ("no_arbitrage", "arbitrage", "feasible_flow", "cut_blocked")
B2_KINDS = ("tight", "strict_gap", "counterexample", "valid")
ALL_PREDICTIONS = (*v3_pose.ALL_PREDICTIONS, *B1_KINDS, *B2_KINDS)


def check_prediction(public, prediction, supplied=None):
    task = public.get("task") if isinstance(public, dict) else None
    if task not in (farkas.TASK, ineq.TASK):
        return v3_pose.check_prediction(public, prediction, supplied)
    allowed = B1_KINDS if task == farkas.TASK else B2_KINDS
    need(prediction in allowed, "invalid_prediction")
    evidence = blind(public)
    check(public, evidence)
    cert = evidence["proof"]["source"]
    actual = cert["kind"]
    hit = actual == prediction

    if actual == "no_arbitrage":
        text = "已配出严格为正的状态权重，所有合约报价精确对齐。"
    elif actual == "arbitrage":
        text = f"发现零/负支出无亏组合，当期支出 {cert['cost']}，各结果兑付 {cert['state_payoffs']}。"
    elif actual == "feasible_flow":
        text = f"存在满足守恒与管道上限的可行流，源点净流出 {cert['net_outflow']}。"
    elif actual == "cut_blocked":
        text = f"节点集 {cert['cut']} 形成瓶颈，正向跨界容量仅 {cert['cut_capacity']}。"
    elif actual == "tight":
        text = f"已在有理多项式环中核验平方和恒等式，且在可行点 {cert['equality_point']} 处精准取等。"
    elif actual == "valid":
        if cert.get("equality_point") is not None:
            text = f"已在有理多项式环中核验平方和恒等式，且在可行点 {cert['equality_point']} 处可取等。"
        elif Q(cert["gap"]) > 0:
            text = f"已在有理多项式环中核验不等式恒成立，且已证存在严格正差值 {cert['gap']}（无可行取等点）。"
        else:
            text = "已在有理多项式环中核验不等式恒成立（是否存在可行取等点尚未单独证明）。"
    elif actual == "strict_gap":
        text = f"不等式成立但永远留有严格正差值 {cert['gap']}，无法取等。"
    else:
        text = f"在可行点 {cert['point']} 处左边 {cert['lhs_value']} < 右边 {cert['rhs_value']}，命题被推翻。"

    info = {
        "prediction": prediction,
        "actual": actual,
        "hit": hit,
        "evidence": evidence,
        "feedback": ("预测命中。" if hit else "预测与证据不符。") + text,
    }
    if supplied is not None:
        try:
            check(public, supplied)
            src = supplied["proof"]["source"]
            need(src.get("kind") == actual, "wrong_kind")
            info["witness"] = {"valid": True, "supports_prediction": hit, "scope": "given_problem"}
        except ValueError as exc:
            info["witness"] = {"valid": False, "reason": str(exc)}
    return info
