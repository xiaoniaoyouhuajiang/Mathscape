"""Extend pose-check to matrix_orbit/v1 while delegating v1/v2 tasks unchanged."""
from ..core import blind, check, need
from ..v2 import pose as v2_pose
from . import matrix as mat

MATRIX_KINDS = ("diagonal", "jordan", "contractive", "transient", "lyapunov")
ALL_PREDICTIONS = ("recoverable", "ambiguous", "inconsistent", *MATRIX_KINDS)


def check_prediction(public, prediction, supplied=None):
    task = public.get("task") if isinstance(public, dict) else None
    if task != mat.TASK:
        return v2_pose.check_prediction(public, prediction, supplied)
    need(prediction in MATRIX_KINDS, "invalid_prediction")
    evidence = blind(public)
    check(public, evidence)
    cert = evidence["proof"]["source"]
    actual = cert["kind"]
    hit = actual == prediction
    if actual in ("diagonal", "jordan"):
        text = ("已找到可逆基底将原表完全拆成独立缩放。" if actual == "diagonal"
                else "特征重根方向几何重数不足，出现不可拆解的耦合块。")
    elif actual == "transient":
        text = f"长期虽趋向零，但 {evidence['action']['k']} 步内平方和放大至起点的 {cert['ratio']} 倍。"
    else:
        text = "已由对称主子式验证每按一次打分严格下降。"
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
