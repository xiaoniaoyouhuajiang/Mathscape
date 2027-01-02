"""Decoupled Verifiers, 5-stage Review Builder, and Gate A Consistency Checker for `gym/1`.

Core invariants:
1. Verifiers read ONLY `public` mathematical inputs (never generator metadata or teacher labels).
2. `unknown` is strictly separated from `ambiguous`, `false`, or `counterexample`.
3. Rejecting a witness NEVER disproves the proposition (`disproves_proposition` is always `False`).
4. Valid self-supplied witnesses are accepted directly even when default solver search misses.
5. `ReaderPacket` NEVER contains `TeacherPacket`, certificates, generator names, hints revealing
   solutions, reference answer digests, or conclusion-leaking labels.
6. Every review stage binds explicit `fact_ids` recomputed dynamically from `public` and
   verified certificates; zero hardcoded domain numbers and zero jargon before Stage 4.
"""
from fractions import Fraction as Q
import re

from ..domains.observation import Problem, dot, vector, wire
from ..domains.verifier import InvalidCertificate, verify as verify_linear_source
from ..lab import affine, core as lab_core, observation
from ..lab.view import form
from ..lab.v2 import temporal
from ..lab.v3 import matrix
from ..lab.v4 import farkas, inequality
from .contracts import (
    GymError,
    POLICY_VERSION,
    canonical_digest,
    canonical_rational,
    make_verification_result,
    reject_floats,
    require,
    sha256_bytes,
)
from .domains import (
    DOMAIN_BY_TASK,
    DomainEntry,
    answer_format_for,
    extract_conclusion_and_scope,
    parse_public,
)
from .generators import FORBIDDEN_CODE_KEYS

REVIEW_VERSION = "gym-review/1"

STAGE_TITLES = (
    "痛点直击",
    "构造因果",
    "孪生反差翻转",
    "事后命名",
    "往高楼看一眼",
)

FORBIDDEN_BEFORE_STAGE_4_RE = re.compile(
    r"Farkas|farkas|对偶|风险中性|无套利|套利|鞅|状态价格|最小割|最大流|线性规划|LP|单纯形|"
    r"SOS|平方和分解|半正定|正定|SDP|Gram|Positivstellensatz|齐次|量纲|柯西|均值不等式|"
    r"矩阵|向量|特征|秩|核空间|零空间|不动点|奇环|可观性|RDTX|引理|定理"
)

FORBIDDEN_READER_KEYS = frozenset({
    "teacher",
    "teacher_packet",
    "certificate",
    "certificates",
    "proof",
    "proofs",
    "conclusion",
    "conclusions",
    "generator_ref",
    "generator",
    "answer",
    "answer_digest",
    "reference_answer",
    "target_label",
    "verdict",
    "review",
    "hints",
    "progressive_hints",
})


def _reject_scripts(obj, path: str = "$") -> None:
    if isinstance(obj, dict):
        for k, v in obj.items():
            if isinstance(k, str) and k.lower() in FORBIDDEN_CODE_KEYS:
                raise GymError("code_forbidden", f"executable key forbidden at {path}.{k}")
            _reject_scripts(v, f"{path}.{k}")
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            _reject_scripts(v, f"{path}[{i}]")


def _check_limits(limits: dict | None) -> tuple[int | None, int | None]:
    if limits is None:
        return None, None
    require(isinstance(limits, dict), "invalid_limits", "limits must be an object")
    reject_floats(limits, "limits")
    allowed = {"max_actions", "max_steps"}
    require(set(limits) <= allowed, "invalid_limits", "unknown limit keys")
    max_actions = limits.get("max_actions")
    max_steps = limits.get("max_steps")
    if max_actions is not None:
        require(type(max_actions) is int and 0 <= max_actions <= 10_000, "invalid_limits")
    if max_steps is not None:
        require(type(max_steps) is int and 0 <= max_steps <= 10_000, "invalid_limits")
    return max_actions, max_steps


def _tup(xs) -> str:
    return "（" + "，".join(str(x) for x in xs) + "）"


def solve_public(public: dict, limits: dict | None = None) -> dict:
    """Independently solve a public-only problem and return a `VerificationResult`.

    Never coerces `unknown` into `ambiguous`, `false`, or `counterexample`.
    """
    max_actions, _ = _check_limits(limits)
    if not isinstance(public, dict):
        return make_verification_result(
            status="invalid_input",
            domain_task="<unknown>",
            reason_code="invalid_problem",
            details={"message": "public must be an object"},
        )
    task = public.get("task")
    if not isinstance(task, str) or not task:
        return make_verification_result(
            status="invalid_input",
            domain_task="<unknown>",
            reason_code="invalid_problem",
            details={"message": "missing or invalid task"},
        )
    if task not in DOMAIN_BY_TASK:
        return make_verification_result(
            status="unsupported",
            domain_task=task,
            reason_code="unknown_task",
            details={"message": f"unsupported domain task: {task}"},
        )

    try:
        entry, parsed, clean = parse_public(public)
    except GymError as exc:
        return make_verification_result(
            status="invalid_input",
            domain_task=task,
            reason_code=exc.code,
            details={"message": exc.message},
        )

    tried = 0
    for action in entry.module.actions(parsed):
        if max_actions is not None and tried >= max_actions:
            return make_verification_result(
                status="unknown",
                domain_task=entry.task,
                reason_code="budget_exceeded",
                details={"tried_actions": tried, "max_actions": max_actions},
            )
        tried += 1
        try:
            record = lab_core.prove(clean, action)
        except lab_core.Reject:
            continue
        conclusion, scope = extract_conclusion_and_scope(entry, parsed, record)
        return make_verification_result(
            status="verified",
            domain_task=entry.task,
            conclusion=conclusion,
            scope=scope,
            certificate=record,
            details={"tried_actions": tried},
        )

    return make_verification_result(
        status="unknown",
        domain_task=entry.task,
        reason_code="unsolved_within_solver",
        details={"tried_actions": tried},
    )


def _match_claim(entry: DomainEntry, conclusion: dict, scope: str, claim) -> tuple[bool, str | None]:
    if claim is None:
        return True, None
    if isinstance(claim, str):
        if entry.task == affine.TASK:
            try:
                want = canonical_rational(claim)
            except GymError:
                return False, "claim_format_invalid"
            return (want == canonical_rational(conclusion["value"])), (
                None if want == canonical_rational(conclusion["value"]) else "claim_mismatch"
            )
        return (claim == conclusion["kind"]), (None if claim == conclusion["kind"] else "claim_mismatch")
    if isinstance(claim, dict):
        reject_floats(claim, "claim")
        if "kind" in claim and claim["kind"] != conclusion["kind"]:
            return False, "claim_mismatch"
        if "value" in claim:
            if "value" not in conclusion or conclusion["value"] is None:
                return False, "claim_mismatch"
            try:
                if canonical_rational(claim["value"]) != canonical_rational(conclusion["value"]):
                    return False, "claim_mismatch"
            except GymError:
                return False, "claim_format_invalid"
        if "has_fixed_point" in claim:
            if bool(claim["has_fixed_point"]) != bool(conclusion.get("has_fixed_point")):
                return False, "claim_mismatch"
        if "fixed_point" in claim:
            if claim["fixed_point"] is None:
                if conclusion.get("fixed_point") is not None:
                    return False, "claim_mismatch"
            else:
                if conclusion.get("fixed_point") is None:
                    return False, "claim_mismatch"
                try:
                    if canonical_rational(claim["fixed_point"]) != canonical_rational(conclusion["fixed_point"]):
                        return False, "claim_mismatch"
                except GymError:
                    return False, "claim_format_invalid"
        if "scope" in claim and claim["scope"] != scope:
            return False, "scope_mismatch"
        return True, None
    return False, "claim_format_invalid"


def _coerce_linear_source_certificate(parsed: Problem, witness: dict) -> dict | None:
    """Convert a direct linear source certificate (`{kind: ...}`) into a canonical verified record."""
    if not isinstance(witness, dict) or "kind" not in witness:
        return None
    cert = witness
    if cert.get("kind") == "recoverable" and "weights" in cert:
        verify_linear_source(parsed, cert)
        action = {"op": "combine", "vector": cert["weights"]}
        return lab_core.prove(parsed.public(), action)
    if cert.get("kind") == "ambiguous" and "x" in cert and "other" in cert:
        verify_linear_source(parsed, cert)
        x = vector(cert["x"], len(parsed.c))
        other = vector(cert["other"], len(parsed.c))
        diff = tuple(b - a for a, b in zip(x, other))
        action = {"op": "perturb", "vector": wire(diff)}
        return lab_core.prove(parsed.public(), action)
    if cert.get("kind") == "inconsistent" and "weights" in cert:
        verify_linear_source(parsed, cert)
        action = {"op": "contradiction", "vector": cert["weights"]}
        return lab_core.prove(parsed.public(), action)
    raise lab_core.Reject("invalid_source_certificate")


def verify_witness(
    public: dict,
    witness: dict,
    claim=None,
    scope: str | None = None,
) -> dict:
    """Independently verify a supplied witness against a public problem.

    Accepts:
    - Full `{action, proof}` record (verified via `lab_core.check`)
    - Raw action `{op, ...}` (constructed and independently verified via `lab_core.prove`)
    - Direct linear source certificate `{kind, ...}` for `linear_observation/v1`

    Rejecting a witness NEVER disproves the proposition (`disproves_proposition` is always `False`).
    """
    entry, parsed, clean = parse_public(public)
    require(isinstance(witness, dict), "invalid_witness", "witness must be an object")
    reject_floats(witness, "witness")
    _reject_scripts(witness, "witness")
    if scope is not None:
        require(isinstance(scope, str) and scope in entry.scopes, "invalid_scope", f"unknown scope: {scope!r}")

    try:
        if set(witness) == {"action", "proof"} and isinstance(witness["action"], dict) and isinstance(witness["proof"], dict):
            lab_core.check(clean, witness)
            record = witness
        elif "op" in witness:
            if entry.task == observation.TASK and witness.get("op") == "source_certificate":
                require("certificate" in witness and isinstance(witness["certificate"], dict), "invalid_witness")
                record = _coerce_linear_source_certificate(parsed, witness["certificate"])
            else:
                record = lab_core.prove(clean, witness)
        elif entry.task == observation.TASK and "kind" in witness:
            record = _coerce_linear_source_certificate(parsed, witness)
        else:
            raise lab_core.Reject("invalid_witness_shape")
    except (lab_core.Reject, InvalidCertificate, GymError) as exc:
        code = exc.code if isinstance(exc, GymError) else str(exc)
        return {
            "schema": "gym-verify/1",
            "verdict": "rejected",
            "disproves_proposition": False,
            "domain_task": entry.task,
            "reason_code": code,
            "conclusion": None,
            "scope": None,
            "certificate": None,
        }

    conclusion, verified_scope = extract_conclusion_and_scope(entry, parsed, record)
    if scope is not None and scope != verified_scope:
        return {
            "schema": "gym-verify/1",
            "verdict": "rejected",
            "disproves_proposition": False,
            "domain_task": entry.task,
            "reason_code": "scope_mismatch",
            "conclusion": conclusion,
            "scope": verified_scope,
            "certificate": record,
        }

    ok_claim, claim_reason = _match_claim(entry, conclusion, verified_scope, claim)
    if not ok_claim:
        return {
            "schema": "gym-verify/1",
            "verdict": "rejected",
            "disproves_proposition": False,
            "domain_task": entry.task,
            "reason_code": claim_reason or "claim_mismatch",
            "conclusion": conclusion,
            "scope": verified_scope,
            "certificate": record,
        }

    return {
        "schema": "gym-verify/1",
        "verdict": "accepted",
        "disproves_proposition": False,
        "domain_task": entry.task,
        "reason_code": None,
        "conclusion": conclusion,
        "scope": verified_scope,
        "certificate": record,
    }


def judge_submission(
    public: dict,
    *,
    prediction=None,
    witness: dict | None = None,
    scope: str | None = None,
    limits: dict | None = None,
) -> dict:
    """Judge a learner prediction and/or witness on a (possibly edited) public problem.

    Strictly separates `prediction_verdict`, `witness_verdict`, `scope`, and host-only `evidence`.
    If default solving returns `unknown` but a valid self-supplied `witness` is accepted,
    the verified witness conclusion is used to judge `prediction`.
    """
    if prediction is not None:
        reject_floats(prediction, "prediction")
        _reject_scripts(prediction, "prediction")
    if witness is not None:
        require(isinstance(witness, dict), "invalid_witness", "witness must be an object")
        reject_floats(witness, "witness")
        _reject_scripts(witness, "witness")

    solved = solve_public(public, limits=limits)
    if solved["status"] in ("invalid_input", "unsupported"):
        return {
            "schema": "gym-judge/1",
            "status": solved["status"],
            "domain_task": solved["domain_task"],
            "prediction_verdict": "unknown" if prediction is not None else "not_provided",
            "witness_verdict": "rejected" if witness is not None else "not_provided",
            "scope": None,
            "reason_code": solved["reason_code"],
            "solved": solved,
            "witness_result": None,
            "learner_projection": {
                "status": solved["status"],
                "prediction_verdict": "unknown" if prediction is not None else "not_provided",
                "witness_verdict": "rejected" if witness is not None else "not_provided",
                "scope": None,
                "reason_code": solved["reason_code"],
            },
        }

    entry, parsed, clean = parse_public(public)
    witness_result = None
    if witness is not None:
        witness_result = verify_witness(clean, witness, claim=None, scope=scope)
        witness_verdict = witness_result["verdict"]
    else:
        witness_verdict = "not_provided"

    # Determine authoritative verified conclusion/scope from either solver or accepted witness.
    auth_conclusion = None
    auth_scope = None
    auth_certificate = None
    if solved["status"] == "verified":
        auth_conclusion = solved["conclusion"]
        auth_scope = solved["scope"]
        auth_certificate = solved["certificate"]
    elif witness_result is not None and witness_result["verdict"] == "accepted":
        auth_conclusion = witness_result["conclusion"]
        auth_scope = witness_result["scope"]
        auth_certificate = witness_result["certificate"]

    if prediction is None:
        prediction_verdict = "not_provided"
        pred_reason = None
    elif auth_conclusion is None:
        prediction_verdict = "unknown"
        pred_reason = solved["reason_code"] or "unsolved_within_solver"
    else:
        ok_pred, pred_reason = _match_claim(entry, auth_conclusion, auth_scope, prediction)
        if ok_pred and scope is not None and scope != auth_scope:
            ok_pred = False
            pred_reason = "scope_mismatch"
        prediction_verdict = "correct" if ok_pred else "incorrect"

    reason_code = pred_reason or (
        witness_result["reason_code"] if witness_result is not None and witness_verdict != "accepted" else (
            None if auth_conclusion is not None else solved["reason_code"]
        )
    )
    overall_status = "verified" if auth_conclusion is not None else "unknown"

    host_feedback = {
        "conclusion": auth_conclusion,
        "scope": auth_scope,
        "certificate_sha256": canonical_digest(auth_certificate) if auth_certificate is not None else None,
        "statement": entry.module.statement(parsed),
    }
    return {
        "schema": "gym-judge/1",
        "status": overall_status,
        "domain_task": entry.task,
        "prediction_verdict": prediction_verdict,
        "witness_verdict": witness_verdict,
        "scope": auth_scope,
        "reason_code": reason_code,
        "solved": solved,
        "witness_result": witness_result,
        "host_feedback": host_feedback,
        "learner_projection": {
            "status": overall_status,
            "prediction_verdict": prediction_verdict,
            "witness_verdict": witness_verdict,
            "scope": auth_scope,
            "reason_code": reason_code,
        },
    }


def _linear_hints(parsed: Problem, record: dict) -> list[str]:
    """Safe, anti-jargon 5-level progressive hints for `linear_observation/v1` (all action ops)."""
    act = record["action"]
    src = record["proof"]["source"]
    target_txt = form(parsed.c)
    if act.get("op") == "rows" and act.get("steps"):
        return list(observation.hints(parsed, record))

    eq_count = len(parsed.A)
    first_eq = f"{form(parsed.A[0])} = {parsed.y[0]}"
    if src["kind"] == "recoverable":
        w_txt = _tup(src["weights"])
        return [
            f"题目只关心 {target_txt}，不需要把每一个未知数都单独算出来。",
            f"先看第一条记录 {first_eq}，注意其余 {eq_count - 1} 条记录里哪些量重复出现。",
            "试试给每条记录配一个加减倍数，把不需要的未知数全部抵消掉。",
            f"把每条记录乘上合适系数后相加，核对左边是否恰好拼出 {target_txt}。",
            f"按系数 {w_txt} 把各条记录线性组合相加，右边恰好得到 {src['value']}。",
        ]
    if src["kind"] == "ambiguous":
        x1, x2 = _tup(src["x"]), _tup(src["other"])
        return [
            f"先试着凑一组满足全部 {eq_count} 条记录的数字，记下此时 {target_txt} 的值。",
            "想一想：能不能把某些未知数一增一减，使所有已知记录的读数完全不变？",
            "如果只调动几个相互关联的量，让每条式子的变化量正好相抵，读数就不会变。",
            f"检查你构造的两组不同数字，确认它们代回所有记录都成立，但 {target_txt} 的值不同。",
            f"例如两组不同状态 {x1} 与 {x2} 满足全部读数，但目标 {target_txt} 的取值不相同。",
        ]
    w_txt = _tup(src["weights"])
    return [
        "不要急着解每个未知数，先看看几条记录之间有没有互相打架的地方。",
        f"把几条记录加加减减，试着让左边的未知数全部抵消成 0（从 {first_eq} 入手）。",
        "如果左边所有未知数都消光了，右边算出来的数也必须是 0 才说得通。",
        "只要找到一种加减配方，使左边变成 0 而右边不等于 0，就说明记录互相矛盾。",
        f"按系数 {w_txt} 组合各条记录，左边全部消为 0，右边却非零，因此没有任何一致解。",
    ]


def build_item_hints(entry: DomainEntry, parsed, record: dict) -> list[str]:
    """Return 5 distinct progressive hints for a single item, strictly anti-jargon."""
    if entry.task == observation.TASK:
        hints = _linear_hints(parsed, record)
    else:
        hints = list(entry.module.hints(parsed, record))
    require(len(hints) == 5, "invalid_hints_count", f"expected 5 hints, got {len(hints)}")
    require(len(set(hints)) == 5, "duplicate_hints", "progressive hints must be distinct")
    for h in hints:
        require(isinstance(h, str) and len(h.strip()) > 0, "empty_hint")
        m = FORBIDDEN_BEFORE_STAGE_4_RE.search(h)
        if m is not None:
            raise GymError("jargon_in_hints", f"forbidden term {m.group(0)!r} in hint")
    return hints


def _extract_item_facts(item_id: str, entry: DomainEntry, parsed, record: dict, conc: dict, scope: str) -> list[dict]:
    """Compute exact dynamic facts for one item strictly from `public` and verified `record`."""
    facts: list[dict] = []

    def add(key: str, label: str, value: str, source_ref: str) -> None:
        facts.append({
            "fact_id": f"{item_id}.{key}",
            "item_id": item_id,
            "label": label,
            "value": str(value),
            "source_ref": source_ref,
        })

    src = record["proof"]["source"]
    add("verdict", "判定结论", conc["kind"], f"certificate:{item_id}.proof.source.kind")
    add("scope", "结论作用域", scope, f"certificate:{item_id}.scope")

    if entry.task == observation.TASK:
        add("target", "待求组合", form(parsed.c), f"public:{item_id}.c")
        add("equations_count", "观测条数", str(len(parsed.A)), f"public:{item_id}.A")
        if conc["kind"] == "recoverable":
            add("value", "唯一确定值", conc["value"], f"certificate:{item_id}.proof.source.value")
            add("weights", "组合权重", _tup(src["weights"]), f"certificate:{item_id}.proof.source.weights")
        elif conc["kind"] == "ambiguous":
            add("state_1", "合法状态一", _tup(src["x"]), f"certificate:{item_id}.proof.source.x")
            add("state_2", "合法状态二", _tup(src["other"]), f"certificate:{item_id}.proof.source.other")
        else:
            add("weights", "矛盾组合权重", _tup(src["weights"]), f"certificate:{item_id}.proof.source.weights")

    elif entry.task == affine.TASK:
        add("steps", "步数 N", str(parsed.N), f"public:{item_id}.N")
        add("initial", "起点", str(parsed.initial), f"public:{item_id}.initial")
        add("value", "第 N 步数值", conc["value"], f"certificate:{item_id}.proof.source.value")
        add("has_fixed_point", "是否存在不动参照值", "是" if conc["has_fixed_point"] else "否",
            f"certificate:{item_id}.proof.source.fixed_point_exists")
        if conc["fixed_point"] is not None:
            add("fixed_point", "唯一参照值", conc["fixed_point"], f"public:{item_id}.(L,M,B)")

    elif entry.task == temporal.TASK:
        add("rounds", "观测轮数", str(len(parsed.y)), f"public:{item_id}.y")
        add("target", "初始待求组合", form(parsed.c), f"public:{item_id}.c")
        if conc["kind"] == "recoverable":
            add("value", "唯一确定值", conc["value"], f"certificate:{item_id}.proof.source.value")
        elif conc["kind"] == "ambiguous":
            add("state_1", "合法初态一", _tup(src["x"]), f"certificate:{item_id}.proof.source.x")
            add("state_2", "合法初态二", _tup(src["other"]), f"certificate:{item_id}.proof.source.other")

    elif entry.task == matrix.TASK:
        add("goal", "考察目标", parsed.goal, f"public:{item_id}.goal")
        add("dim", "格子数", str(len(parsed.M)), f"public:{item_id}.M")
        if "det" in src:
            add("det", "变换缩放因子", str(src["det"]), f"certificate:{item_id}.proof.source.det")
        if "ratio" in src:
            add("ratio", "最大放大倍率", str(src["ratio"]), f"certificate:{item_id}.proof.source.ratio")
        if "loss_minors" in src:
            add("loss_minors", "能耗递减检验值", _tup(src["loss_minors"]), f"certificate:{item_id}.proof.source.loss_minors")

    elif entry.task == farkas.TASK:
        add("skin", "问题场景", parsed.skin, f"public:{item_id}.skin")
        if parsed.skin == "arbitrage":
            add("prices", "今日报价", _tup(parsed.public()["prices"]), f"public:{item_id}.prices")
            if conc["kind"] == "no_arbitrage":
                add("discount_sum", "状态权重总和", str(src["discount_sum"]),
                    f"certificate:{item_id}.proof.source.discount_sum")
            else:
                add("cost", "组合净支出", str(src["cost"]), f"certificate:{item_id}.proof.source.cost")
                add("state_payoffs", "明日各情况兑付", _tup(src["state_payoffs"]),
                    f"certificate:{item_id}.proof.source.state_payoffs")
        else:
            # Dynamically computed from edges — NEVER hardcoded!
            src_cap = sum(cap for u, _, cap in parsed.edges if u == parsed.source)
            dst_cap = sum(cap for _, v, cap in parsed.edges if v == parsed.sink)
            add("target", "目标输送量", str(parsed.target), f"public:{item_id}.target")
            add("source_out_cap", "起点发出管道总上限", str(src_cap), f"public:{item_id}.edges")
            add("sink_in_cap", "终点接入管道总上限", str(dst_cap), f"public:{item_id}.edges")
            if conc["kind"] == "feasible_flow":
                add("net_outflow", "净输送量", str(src["net_outflow"]),
                    f"certificate:{item_id}.proof.source.net_outflow")
            else:
                add("cut", "阻断圈内节点", str(src["cut"]), f"certificate:{item_id}.proof.source.cut")
                add("cut_capacity", "跨界上限总和", str(src["cut_capacity"]),
                    f"certificate:{item_id}.proof.source.cut_capacity")

    elif entry.task == inequality.TASK:
        pub_d = parsed.public()
        add("lhs", "左式", pub_d["lhs"], f"public:{item_id}.lhs")
        add("rhs", "右式", pub_d["rhs"], f"public:{item_id}.rhs")
        add("goal", "考察目标", parsed.goal, f"public:{item_id}.goal")
        if conc["kind"] == "counterexample":
            add("point", "反例位置", _tup(src["point"]), f"certificate:{item_id}.proof.source.point")
            add("lhs_value", "反例左值", str(src["lhs_value"]), f"certificate:{item_id}.proof.source.lhs_value")
            add("rhs_value", "反例右值", str(src["rhs_value"]), f"certificate:{item_id}.proof.source.rhs_value")
        else:
            add("gap", "最小差额", str(src["gap"]), f"certificate:{item_id}.proof.source.gap")
            eq_pt = src.get("equality_point")
            add("equality_point", "取等位置", _tup(eq_pt) if eq_pt is not None else "无可行取等点",
                f"certificate:{item_id}.proof.source.equality_point")
            tb = conc.get("traceback")
            if tb is not None:
                add("conflict_status", "冲突核验状态", str(tb["conflict_status"]),
                    f"certificate:{item_id}.traceback.conflict_status")
                add("conflict_step", "首次冲突步号",
                    str(tb["conflict_step"]) if tb["conflict_step"] is not None else "无",
                    f"certificate:{item_id}.traceback.conflict_step")
                add("unreachable_steps", "单步不可达步号",
                    str(tb["unreachable_steps"]),
                    f"certificate:{item_id}.traceback.unreachable_steps")

    return facts


def _compute_changed_fields(clean_publics: list[dict]) -> dict[str, list]:
    if len(clean_publics) <= 1:
        return {}
    keys = sorted(set().union(*(p.keys() for p in clean_publics)) - {"task", "field"})
    diff = {}
    for k in keys:
        vals = [p.get(k) for p in clean_publics]
        if any(v != vals[0] for v in vals[1:]):
            diff[k] = vals
    return diff


def _domain_naming(task: str) -> tuple[dict[str, str], str]:
    table = {
        observation.TASK: (
            {
                "R": "有理数线性观测方程组 A x = y 下对目标线性泛函 c·x 的可辨识性判定",
                "D": "行空间组合系数 w（wᵀA = c）、核空间扰动 h（Ah = 0, c·h ≠ 0）与矛盾证人",
                "T": "行消元等价变换与图传播重算，把多变量观测转写为低耦合差分网络",
                "X": "可恢复权重证书、双状态不可区分证书与矛盾线性组合证书三选一",
            },
            "二楼和三楼的逆问题、信号重建与控制可观性，都把“能否从有限观测唯一恢复目标量”归结为同一套线性空间择一结构。",
        ),
        affine.TASK: (
            {
                "R": "有理数域上一阶仿射递推 L·xₙ₊₁ = M·xₙ + B 的闭式求值",
                "D": "平移参照点 s（不动点）或常步长漂移 d，将仿射律化为纯等比或纯常值",
                "T": "坐标平移共轭 yₙ = xₙ − s 或线性去漂移 yₙ = xₙ − n·d",
                "X": "精确有理数闭式结果与逐项递推独立核验一致",
            },
            "高楼层的微分方程特解平移、不动点线性化与李群共轭，都在重复同一个“换参照原点消去常数项”的套路。",
        ),
        temporal.TASK: (
            {
                "R": "跨时刻线性演化 xₜ₊₁ = P xₜ 与观测 yₜ = A xₜ 下对初始目标 c·x₀ 的可观性判定",
                "D": "按时间展开的观测矩阵栈、有限时域核扰动与 P-不变特征不可观方向",
                "T": "把多轮演化拉平为等价观测栈，并将权重沿时间反向拉回初始时刻",
                "X": "时间回拉组合权重、有限轮不可区分初态或跨全时域特征方向证书",
            },
            "控制论中的 Kalman 可观性判据与 Hautus 特征检验，正区分“再多看几轮就能看清”与“特征子空间永远隐身”。",
        ),
        matrix.TASK: (
            {
                "R": "有理矩阵幂轨道 Mᵏ 的结构分解、非正规瞬态放大与二次型李雅普诺夫能量单调性",
                "D": "相似基矩阵 T（对角化/Jordan 块）、初始放大方向 x 与正定度量矩阵 P",
                "T": "基变换 T⁻¹MT 与二次能量函数 V(x) = xᵀPx 的一步差分检验",
                "X": "精确相似基证书、具体 k 步放大轨道或顺序主子式全正的度量证书",
            },
            "在动力系统、流体稳定性与现代控制理论里，仅看谱半径会漏掉非正规系统的巨大瞬态放大，必须区分特征结构与正定能量度量。",
        ),
        farkas.TASK: (
            {
                "R": "线性不等式系统的 Farkas 择一性：金融报价无套利/套利与管网最大流/最小割",
                "D": "严格正状态价格测度与套利组合，或可行流分配与源汇割集",
                "T": "原问题可行性与对偶阻断证书的精确有理数互证",
                "X": "无套利测度 / 净赚套利组合，或满额可行流 / 严格不足的最小割证书",
            },
            "经济学第一基本定价定理、组合优化最大流最小割定理以及线性规划强对偶，在底层共享同一条 Farkas 择一结构。",
        ),
        inequality.TASK: (
            {
                "R": "多项式不等式在 R 或非负象限 R_≥0 上的真伪、紧性、等号可达性与松弛回溯分析",
                "D": "带非负权重的精确平方和（SOS/Gram LDLᵀ）证书、可行取等点、严格正余量或有理反例点",
                "T": "量纲缩放探针扫描次数失配，并对每步松弛的取等条件做精确有理可行性回溯",
                "X": "可机检的精确平方和恒等式、冲突回溯判定或具体反例点代入证伪",
            },
            "高阶分析估计（如 Sobolev / Gagliardo-Nirenberg）与半定规划 SOS 层级，同样先做缩放探针检查次数包络，再用正定分解锁定紧性与余量。",
        ),
    }
    return table[task]


def build_review(
    items: list[dict],
    verified_records: list[dict],
    contrast_spec: dict | None = None,
    review_version: str = REVIEW_VERSION,
) -> dict:
    """Build a 5-stage anti-jargon `ReviewManifest` strictly from verified certificates.

    Re-parses every item's `public` and re-verifies every record via `lab_core.check`.
    Tampered certificates or injected script fields are rejected immediately.
    """
    require(review_version == REVIEW_VERSION, "unsupported_review_version")
    require(isinstance(items, list) and 1 <= len(items) <= 8, "invalid_items")
    require(isinstance(verified_records, list) and len(verified_records) == len(items), "records_length_mismatch")
    contrast_spec = {} if contrast_spec is None else contrast_spec
    require(isinstance(contrast_spec, dict), "invalid_contrast_spec")
    reject_floats(contrast_spec, "contrast_spec")
    _reject_scripts(contrast_spec, "contrast_spec")

    parsed_items = []
    seen_ids = set()
    first_task = None
    all_facts: list[dict] = []
    item_conclusions: dict[str, dict] = {}
    item_scopes: dict[str, str] = {}
    item_hints: dict[str, list[str]] = {}

    for raw_item, record in zip(items, verified_records):
        require(isinstance(raw_item, dict), "invalid_item")
        iid = raw_item.get("item_id")
        require(isinstance(iid, str) and len(iid) > 0 and iid not in seen_ids, "invalid_item_id")
        seen_ids.add(iid)
        pub = raw_item.get("public")
        entry, parsed, clean = parse_public(pub)
        if first_task is None:
            first_task = entry.task
        else:
            require(entry.task == first_task, "mixed_domain_group")

        require(isinstance(record, dict), "invalid_certificate")
        reject_floats(record, f"verified_records[{iid}]")
        _reject_scripts(record, f"verified_records[{iid}]")
        try:
            lab_core.check(clean, record)
        except lab_core.Reject as exc:
            raise GymError("invalid_certificate", f"{iid}: {exc}") from exc

        conc, scope = extract_conclusion_and_scope(entry, parsed, record)
        item_conclusions[iid] = conc
        item_scopes[iid] = scope
        item_hints[iid] = build_item_hints(entry, parsed, record)
        facts = _extract_item_facts(iid, entry, parsed, record, conc, scope)
        all_facts.extend(facts)
        parsed_items.append((iid, entry, parsed, clean, record, conc, scope))

    item_ids = [x[0] for x in parsed_items]
    clean_publics = [x[3] for x in parsed_items]
    changed_fields = _compute_changed_fields(clean_publics)
    changed_keys = sorted(changed_fields.keys())
    all_facts.append({
        "fact_id": "group.changed_fields",
        "item_id": None,
        "label": "对照改动位置",
        "value": "、".join(changed_keys) if changed_keys else "无改动",
        "source_ref": "group:public_diff",
    })

    # Collect per-item fact_ids for precise stage binding
    facts_by_item: dict[str, list[str]] = {iid: [] for iid in item_ids}
    for f in all_facts:
        if f["item_id"] is not None:
            facts_by_item[f["item_id"]].append(f["fact_id"])

    # Compose strictly factual, zero-jargon texts for Stages 1..3
    first_iid, entry0, parsed0, _, rec0, conc0, scope0 = parsed_items[0]
    verdict_summary = "；".join(
        f"{iid} 判定为 {conc['kind']}" for iid, _, _, _, _, conc, _ in parsed_items
    )

    # Stage 1: pain point (plain language, references real numbers from items)
    if entry0.task == farkas.TASK and parsed0.skin == "flow":
        cap_notes = []
        for iid, _, p, _, _, _, _ in parsed_items:
            sc = sum(cap for u, _, cap in p.edges if u == p.source)
            dc = sum(cap for _, v, cap in p.edges if v == p.sink)
            cap_notes.append(f"{iid} 起点总上限为 {sc}、终点总上限为 {dc}、目标为 {p.target}")
        s1_text = (
            "单看起点发出的管道总上限和终点接入的总上限，表面上都够用："
            + "；".join(cap_notes)
            + "。只凭两端总上限，就能放心断定货物一定送得过去吗？"
        )
    elif entry0.task == inequality.TASK:
        s1_text = (
            f"对比本组 {len(parsed_items)} 道不等式题：只靠随手代几个简单数字，"
            f"能区分“刚好能取到等号”“永远差一截正余量”还是“根本就不成立”吗？"
        )
    else:
        s1_text = (
            f"本组共 {len(parsed_items)} 道对照题，表面条件几乎一模一样"
            + (f"（只动了 {'、'.join(changed_keys)}）" if changed_keys else "")
            + "。为什么改动这么小，最终结果却可能完全翻转？"
        )

    # Stage 2: constructive causality (uses verified facts, handles inequality shift=2 vs shift=3 cleanly!)
    cause_lines = []
    for iid, e, p, _, rec, conc, scope in parsed_items:
        src = rec["proof"]["source"]
        if e.task == observation.TASK:
            if conc["kind"] == "recoverable":
                cause_lines.append(f"{iid}：按系数 {_tup(src['weights'])} 组合各条记录，精确算出目标值为 {conc['value']}。")
            elif conc["kind"] == "ambiguous":
                cause_lines.append(f"{iid}：存在两组不同数字 {_tup(src['x'])} 与 {_tup(src['other'])} 满足全部读数，目标值不同。")
            else:
                cause_lines.append(f"{iid}：按系数 {_tup(src['weights'])} 相加左边全消为 0 而右边非零，记录互相冲突。")
        elif e.task == affine.TASK:
            fp_note = f"存在唯一不动参照值 {conc['fixed_point']}" if conc["fixed_point"] is not None else (
                "任意起点都原地不动" if conc["has_fixed_point"] else "每一步固定平移，没有原地不动的参照值"
            )
            cause_lines.append(f"{iid}：{fp_note}；经过 {conc['N']} 步后精确落在 {conc['value']}。")
        elif e.task == temporal.TASK:
            if conc["kind"] == "recoverable":
                cause_lines.append(f"{iid}：把各轮读数回推到最初时刻，唯一锁定目标值为 {conc['value']}。")
            elif scope == "all_time":
                cause_lines.append(f"{iid}：两组初态 {_tup(src['x'])} 与 {_tup(src['other'])} 在以后任意多轮读数中永远完全一致，永远分不开。")
            else:
                cause_lines.append(f"{iid}：两组初态 {_tup(src['x'])} 与 {_tup(src['other'])} 在现有 {len(p.y)} 轮读数内无法区分。")
        elif e.task == matrix.TASK:
            if conc["kind"] in ("diagonal", "jordan"):
                cause_lines.append(f"{iid}：换一组清晰坐标方向后，结果类别为 {conc['kind']}（缩放因子 {src['det']}）。")
            elif conc["kind"] == "transient":
                cause_lines.append(f"{iid}：从特定起点出发经过有限步，平方和被瞬间放大到起点的 {src['ratio']} 倍。")
            else:
                cause_lines.append(f"{iid}：找到按步严格下降的能量尺度（检验值 {_tup(src['loss_minors'])}），每一步都稳步收缩。")
        elif e.task == farkas.TASK:
            if p.skin == "arbitrage":
                if conc["kind"] == "no_arbitrage":
                    cause_lines.append(f"{iid}：存在全为正的各情况权重（总和 {src['discount_sum']}），把每份合约报价严丝合缝撑住。")
                else:
                    cause_lines.append(f"{iid}：可拼出今天净支出 {src['cost']}、明日兑付 {_tup(src['state_payoffs'])} 的零风险白赚组合。")
            else:
                if conc["kind"] == "feasible_flow":
                    cause_lines.append(f"{iid}：存在逐管不超限的真实输送方案，净送出 {src['net_outflow']}。")
                else:
                    cause_lines.append(f"{iid}：把节点 {src['cut']} 划在圈内，所有正向跨界管道总上限只有 {src['cut_capacity']}，严格小于目标 {p.target}。")
        elif e.task == inequality.TASK:
            if conc["kind"] == "counterexample":
                cause_lines.append(f"{iid}：代入 {_tup(src['point'])}，左边是 {src['lhs_value']}，右边是 {src['rhs_value']}，一击推翻。")
            elif conc["equality_point"] is not None:
                cause_lines.append(f"{iid}：差式可写成非负平方之和，最小差额为 {src['gap']}，且在 {_tup(src['equality_point'])} 处精准取等。")
            else:
                tb = conc.get("traceback")
                extra_tb = ""
                if tb is not None:
                    if tb["conflict_status"] == "step_individually_unreachable":
                        extra_tb = f"（第 {tb['unreachable_steps']} 步单独在允许范围里就取不到 0）"
                    elif tb["conflict_status"] == "certified" and tb["conflict_step"] is not None:
                        extra_tb = f"（前 {tb['conflict_step'] - 1} 步还能共同取 0，叠加到第 {tb['conflict_step']} 步发生冲突）"
                cause_lines.append(f"{iid}：差式恒大于等于正余量 {src['gap']}，在题目范围内找不到同时取等的点{extra_tb}。")
    s2_text = "\n".join(cause_lines)

    # Stage 3: twin contrast flip (references every item_id + dynamic diff)
    flip_header = (
        f"对照 {' 与 '.join(item_ids)}："
        + (f"只改动了 {'、'.join(changed_keys)}。" if changed_keys else "聚焦同题结构的核验对比。")
    )
    s3_text = flip_header + "\n" + verdict_summary + "。"

    # Verify Stages 1..3 pass anti-jargon check strictly!
    for idx_s, txt in enumerate((s1_text, s2_text, s3_text), 1):
        m = FORBIDDEN_BEFORE_STAGE_4_RE.search(txt)
        if m is not None:
            raise GymError("jargon_before_stage_4", f"stage {idx_s} leaked forbidden term: {m.group(0)!r}")

    # Stage 4 & Stage 5: formal naming & higher-floor perspective
    names, up_text = _domain_naming(entry0.task)
    s4_text = "　".join(f"{k} · {v}" for k, v in names.items())

    all_fact_ids = [f["fact_id"] for f in all_facts]
    per_item_verdict_fids = [f"{iid}.verdict" for iid in item_ids]

    stages = [
        {
            "stage_index": 1,
            "block_id": "stage_1",
            "title": STAGE_TITLES[0],
            "text": s1_text,
            "fact_ids": [fid for iid in item_ids for fid in facts_by_item[iid][:2]] + ["group.changed_fields"],
            "affected_item_ids": list(item_ids),
            "requires_unlocked_items": list(item_ids),
            "data": {"item_ids": list(item_ids), "changed_fields": changed_keys},
        },
        {
            "stage_index": 2,
            "block_id": "stage_2",
            "title": STAGE_TITLES[1],
            "text": s2_text,
            "fact_ids": [fid for iid in item_ids for fid in facts_by_item[iid]],
            "affected_item_ids": list(item_ids),
            "requires_unlocked_items": list(item_ids),
            "data": {"conclusions": item_conclusions, "scopes": item_scopes},
        },
        {
            "stage_index": 3,
            "block_id": "stage_3",
            "title": STAGE_TITLES[2],
            "text": s3_text,
            "fact_ids": per_item_verdict_fids + ["group.changed_fields"],
            "affected_item_ids": list(item_ids),
            "requires_unlocked_items": list(item_ids),
            "data": {"changed_fields": changed_fields, "contrast_spec": contrast_spec},
        },
        {
            "stage_index": 4,
            "block_id": "stage_4",
            "title": STAGE_TITLES[3],
            "text": s4_text,
            "fact_ids": per_item_verdict_fids,
            "affected_item_ids": list(item_ids),
            "requires_unlocked_items": list(item_ids),
            "data": {"roles": names},
        },
        {
            "stage_index": 5,
            "block_id": "stage_5",
            "title": STAGE_TITLES[4],
            "text": up_text,
            "fact_ids": all_fact_ids,
            "affected_item_ids": list(item_ids),
            "requires_unlocked_items": list(item_ids),
            "data": {"domain_task": entry0.task, "item_ids": list(item_ids)},
        },
    ]

    unlock_dependencies = []
    for iid in item_ids:
        unlock_dependencies.append({
            "block_id": f"item_feedback:{iid}",
            "kind": "single_item_feedback",
            "requires_items": [iid],
            "affected_item_ids": [iid],
        })
        for lvl in range(1, 6):
            unlock_dependencies.append({
                "block_id": f"item_hint:{iid}:{lvl}",
                "kind": "progressive_hint",
                "requires_items": [],
                "affected_item_ids": [iid],
                "marks_exposed": lvl == 5,
            })
    for st in stages:
        unlock_dependencies.append({
            "block_id": st["block_id"],
            "kind": "group_review_stage",
            "requires_items": list(item_ids),
            "affected_item_ids": list(item_ids),
            "marks_exposed": True,
        })

    return {
        "schema": "gym-review/1",
        "review_version": review_version,
        "domain_task": entry0.task,
        "item_ids": item_ids,
        "contrast_spec": contrast_spec,
        "facts": all_facts,
        "stages": stages,
        "item_hints": item_hints,
        "reveal_policy": {
            "single_item_feedback": "independent_only",
            "hint_mode": "per_item_1_to_5",
            "group_review_requires": "all_items_answered_or_explicitly_revealed",
        },
        "unlock_dependencies": unlock_dependencies,
    }


def _scan_forbidden_reader_keys(obj, path: str = "$") -> list[str]:
    found = []
    if isinstance(obj, dict):
        for k, v in obj.items():
            if isinstance(k, str) and k.lower() in FORBIDDEN_READER_KEYS:
                found.append(f"{path}.{k}")
            found.extend(_scan_forbidden_reader_keys(v, f"{path}.{k}"))
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            found.extend(_scan_forbidden_reader_keys(v, f"{path}[{i}]"))
    return found


def build_packet_pair(
    group: dict,
    *,
    origin: str = "builtin",
    contrast_spec: dict | None = None,
) -> tuple[dict, dict, dict]:
    """Compile a `CandidateGroup` into separated `(ReaderPacket, TeacherPacket, GateACheck)`.

    Strictly enforces Gate A:
    1. Independent blind verification of every item in the group (all items must be `verified`).
    2. Complete separation: `ReaderPacket` contains zero certificates, teacher keys, generator names,
       conclusion labels, or answer-bearing hints.
    3. 5-stage anti-jargon review + dynamic fact bindings + per-item 5 hints inside `TeacherPacket`.
    4. Full Gate A 5-way consistency check before returning.
    """
    require(origin in ("builtin", "experiment"), "invalid_origin")
    require(isinstance(group, dict) and isinstance(group.get("items"), list) and len(group["items"]) >= 1,
            "invalid_group")

    spec = group.get("contrast_spec", {}) if contrast_spec is None else contrast_spec
    reader_items = []
    teacher_items = []
    review_input_items = []
    verified_records = []
    domain_task = None

    for idx, it in enumerate(group["items"], 1):
        iid = it.get("item_id", f"item_{idx}")
        pub = it["public"]
        entry, parsed, clean = parse_public(pub)
        if domain_task is None:
            domain_task = entry.task
        else:
            require(entry.task == domain_task, "mixed_domain_group")

        res = solve_public(clean)
        require(res["status"] == "verified", "gate_a_unverified_item",
                f"{iid}: {res['status']} ({res['reason_code']})")

        reader_items.append({
            "item_id": iid,
            "prompt_title": f"问题 {idx}",
            "statement": entry.module.statement(parsed),
            "public": clean,
            "answer_format": answer_format_for(entry, parsed),
            "hint_count": 5,
        })
        teacher_items.append({
            "item_id": iid,
            "conclusion": res["conclusion"],
            "scope": res["scope"],
            "certificate": res["certificate"],
            "certificate_sha256": canonical_digest(res["certificate"]),
        })
        review_input_items.append({"item_id": iid, "public": clean})
        verified_records.append(res["certificate"])

    review = build_review(review_input_items, verified_records, contrast_spec=spec)
    opaque_group_id = "grp_" + canonical_digest({
        "domain_task": domain_task,
        "publics": [it["public"] for it in reader_items],
    })[len("sha256:"):len("sha256:") + 16]

    reader_packet = {
        "schema": "gym-reader-packet/1",
        "packet_id": f"pkt_{opaque_group_id}",
        "origin": origin,
        "experimental": origin != "builtin",
        "group_id": opaque_group_id,
        "domain_task": domain_task,
        "review_version": REVIEW_VERSION,
        "items": reader_items,
        "reveal_policy": review["reveal_policy"],
        "unlock_dependencies": review["unlock_dependencies"],
    }
    reader_canonical_sha = canonical_digest(reader_packet)

    teacher_packet = {
        "schema": "gym-teacher-packet/1",
        "packet_id": reader_packet["packet_id"],
        "origin": origin,
        "policy_version": POLICY_VERSION,
        "reader_canonical_sha256": reader_canonical_sha,
        "domain_task": domain_task,
        "generator_ref": group.get("generator_ref"),
        "seed": group.get("seed"),
        "candidate_index": group.get("candidate_index"),
        "items": teacher_items,
        "review": review,
    }

    gate_a = check_gate_a_consistency(reader_packet, teacher_packet)
    require(gate_a["passed"], "gate_a_failed", "; ".join(gate_a["failures"]))
    return reader_packet, teacher_packet, gate_a


def check_gate_a_consistency(
    reader_packet: dict,
    teacher_packet: dict,
    *,
    raw_reader_bytes: bytes | None = None,
    expected_raw_reader_sha256: str | None = None,
) -> dict:
    """Gate A 5-way consistency verifier between a `ReaderPacket` and `TeacherPacket`.

    Checks:
    1. Reader cleanliness (zero teacher/certificate/generator/hint/answer keys, opaque titles).
    2. Digest binding (`reader_canonical_sha256` and optional raw byte `sha256`).
    3. Independent certificate verification for every item & conclusion/scope equality.
    4. Every review stage `fact_id` exists in `facts` AND every dynamic fact matches freshly
       recomputed values from `public` + verified `certificate` (catches any 1-field tampering!).
    5. Anti-jargon compliance on Stages 1..3 and all 5 hints per item + valid unlock dependencies.
    """
    failures: list[str] = []

    if not isinstance(reader_packet, dict) or reader_packet.get("schema") != "gym-reader-packet/1":
        failures.append("invalid_reader_schema")
    if not isinstance(teacher_packet, dict) or teacher_packet.get("schema") != "gym-teacher-packet/1":
        failures.append("invalid_teacher_schema")
    if failures:
        return {"schema": "gym-gate-a/1", "policy_version": POLICY_VERSION, "passed": False, "failures": failures}

    # Check 1: Reader cleanliness
    leaked_keys = _scan_forbidden_reader_keys(reader_packet)
    if leaked_keys:
        failures.append(f"reader_leaked_keys:{','.join(leaked_keys)}")
    if reader_packet.get("packet_id") != teacher_packet.get("packet_id"):
        failures.append("packet_id_mismatch")

    # Check 2: Digest bindings
    actual_reader_canonical = canonical_digest(reader_packet)
    if teacher_packet.get("reader_canonical_sha256") != actual_reader_canonical:
        failures.append("reader_canonical_sha256_mismatch")
    if raw_reader_bytes is not None and expected_raw_reader_sha256 is not None:
        if sha256_bytes(raw_reader_bytes) != expected_raw_reader_sha256:
            failures.append("reader_raw_sha256_mismatch")

    # Check 3: Independent certificate verification & statement consistency
    r_items = reader_packet.get("items", [])
    t_items = teacher_packet.get("items", [])
    if len(r_items) != len(t_items) or len(r_items) == 0:
        failures.append("items_length_mismatch")
        return {"schema": "gym-gate-a/1", "policy_version": POLICY_VERSION, "passed": False, "failures": failures}

    recomputed_facts: dict[str, dict] = {}
    clean_publics = []
    item_ids = []
    for r_it, t_it in zip(r_items, t_items):
        iid = r_it.get("item_id")
        item_ids.append(iid)
        if iid != t_it.get("item_id"):
            failures.append(f"item_id_mismatch:{iid}")
            continue
        try:
            entry, parsed, clean = parse_public(r_it.get("public"))
        except GymError as exc:
            failures.append(f"invalid_public:{iid}:{exc.code}")
            continue
        clean_publics.append(clean)
        if r_it.get("statement") != entry.module.statement(parsed):
            failures.append(f"statement_drift:{iid}")

        cert = t_it.get("certificate")
        if not isinstance(cert, dict):
            failures.append(f"missing_certificate:{iid}")
            continue
        if t_it.get("certificate_sha256") != canonical_digest(cert):
            failures.append(f"certificate_sha256_mismatch:{iid}")
        try:
            lab_core.check(clean, cert)
        except lab_core.Reject as exc:
            failures.append(f"certificate_invalid:{iid}:{exc}")
            continue

        conc, scope = extract_conclusion_and_scope(entry, parsed, cert)
        if conc != t_it.get("conclusion"):
            failures.append(f"conclusion_mismatch:{iid}")
        if scope != t_it.get("scope"):
            failures.append(f"scope_mismatch:{iid}")

        for f in _extract_item_facts(iid, entry, parsed, cert, conc, scope):
            recomputed_facts[f["fact_id"]] = f

    changed_keys = sorted(_compute_changed_fields(clean_publics).keys())
    recomputed_facts["group.changed_fields"] = {
        "fact_id": "group.changed_fields",
        "item_id": None,
        "label": "对照改动位置",
        "value": "、".join(changed_keys) if changed_keys else "无改动",
        "source_ref": "group:public_diff",
    }

    # Check 4: Review facts & stage bindings match freshly recomputed facts
    review = teacher_packet.get("review")
    if not isinstance(review, dict) or review.get("schema") != "gym-review/1":
        failures.append("invalid_review_schema")
    else:
        fact_map = {f["fact_id"]: f for f in review.get("facts", []) if isinstance(f, dict) and "fact_id" in f}
        for fid, expected_fact in recomputed_facts.items():
            actual_fact = fact_map.get(fid)
            if actual_fact != expected_fact:
                failures.append(f"fact_mismatch:{fid}")
        stages = review.get("stages", [])
        if len(stages) != 5:
            failures.append("review_stages_count_mismatch")
        for st in stages:
            s_idx = st.get("stage_index")
            fids = st.get("fact_ids", [])
            if not fids:
                failures.append(f"stage_missing_fact_ids:{s_idx}")
            for fid in fids:
                if fid not in fact_map:
                    failures.append(f"stage_dangling_fact_id:{s_idx}:{fid}")
            if s_idx in (1, 2, 3):
                m = FORBIDDEN_BEFORE_STAGE_4_RE.search(st.get("text", ""))
                if m is not None:
                    failures.append(f"stage_jargon_leak:{s_idx}:{m.group(0)}")

        # Check 5: Hints & unlock dependency integrity
        item_hints = review.get("item_hints", {})
        for iid in item_ids:
            hs = item_hints.get(iid)
            if not isinstance(hs, list) or len(hs) != 5 or len(set(hs)) != 5:
                failures.append(f"invalid_item_hints:{iid}")
                continue
            for h_idx, h in enumerate(hs, 1):
                if not isinstance(h, str) or not h.strip():
                    failures.append(f"empty_hint:{iid}:{h_idx}")
                elif FORBIDDEN_BEFORE_STAGE_4_RE.search(h):
                    failures.append(f"hint_jargon_leak:{iid}:{h_idx}")

        if reader_packet.get("unlock_dependencies") != review.get("unlock_dependencies"):
            failures.append("unlock_dependencies_mismatch")
        if reader_packet.get("reveal_policy") != review.get("reveal_policy"):
            failures.append("reveal_policy_mismatch")

    return {
        "schema": "gym-gate-a/1",
        "policy_version": POLICY_VERSION,
        "passed": len(failures) == 0,
        "failures": failures,
    }
