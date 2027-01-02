"""Six-domain registry and `DomainDescriptor` metadata for `gym/1`.

A Domain defines:
- Public mathematical input schema & strict parser (never accepts teacher/generator metadata),
- Problem goals, answer formats, supported mutations/edits, witness operations, and scopes,
- Certificate semantics mapping verified proofs into canonical `(conclusion, scope)` pairs.

Generators live in `generators.py` and Verifiers live in `verifiers.py`.
"""
from dataclasses import dataclass
from fractions import Fraction as Q

from ..lab import affine, core as lab_core, observation
from ..lab.v2 import temporal
from ..lab.v3 import matrix
from ..lab.v4 import farkas, inequality
from .contracts import GymError, reject_floats, require


@dataclass(frozen=True)
class DomainEntry:
    task: str
    domain_id: str
    title: str
    floor: str
    module: object
    goals: tuple[str, ...]
    answer_formats: dict
    supported_edits: tuple[str, ...]
    witness_ops: tuple[str, ...]
    scopes: tuple[str, ...]
    review_version: str = "gym-review/1"

    def descriptor(self, generator_refs: list[str]) -> dict:
        return {
            "schema": "gym-domain/1",
            "task": self.task,
            "domain_id": self.domain_id,
            "title": self.title,
            "floor": self.floor,
            "goals": list(self.goals),
            "answer_formats": self.answer_formats,
            "supported_edits": list(self.supported_edits),
            "witness_ops": list(self.witness_ops),
            "scopes": list(self.scopes),
            "review_version": self.review_version,
            "generators": list(generator_refs),
        }


DOMAIN_ENTRIES: tuple[DomainEntry, ...] = (
    DomainEntry(
        task=observation.TASK,
        domain_id="linear_observation",
        title="线性观测与组合恢复",
        floor="1F-2F",
        module=observation,
        goals=("determine_target",),
        answer_formats={
            "prediction": {
                "type": "enum",
                "values": ["recoverable", "ambiguous", "inconsistent"],
            },
            "witness": {"type": "action_or_certificate", "ops": ["rows", "combine", "perturb", "contradiction", "source_certificate"]},
        },
        supported_edits=("change_target", "change_reading", "change_row_coefficient", "add_or_drop_row"),
        witness_ops=("rows", "combine", "perturb", "contradiction", "source_certificate"),
        scopes=("given_readings", "given_problem"),
    ),
    DomainEntry(
        task=affine.TASK,
        domain_id="affine_orbit",
        title="仿射递推与参照量平移",
        floor="1F",
        module=affine,
        goals=("evaluate_term", "find_fixed_point"),
        answer_formats={
            "prediction": {
                "type": "exact_rational_or_status",
                "fields": ["value", "fixed_point", "prediction"],
            },
            "witness": {"type": "action", "ops": ["translate", "drift"]},
        },
        supported_edits=("change_multiplier", "change_offset", "change_initial", "change_steps"),
        witness_ops=("translate", "drift"),
        scopes=("given_problem",),
    ),
    DomainEntry(
        task=temporal.TASK,
        domain_id="time_observation",
        title="跨时刻演化观测",
        floor="2F",
        module=temporal,
        goals=("determine_initial_target",),
        answer_formats={
            "prediction": {
                "type": "enum",
                "values": ["recoverable", "ambiguous", "inconsistent"],
            },
            "witness": {"type": "action", "ops": ["weights", "eigen", "finite", "contradiction"]},
        },
        supported_edits=("change_rounds", "change_reading", "change_target", "change_transition"),
        witness_ops=("weights", "eigen", "finite", "contradiction"),
        scopes=("finite_horizon", "all_time", "given_readings"),
    ),
    DomainEntry(
        task=matrix.TASK,
        domain_id="matrix_orbit",
        title="矩阵轨道、瞬态放大与度量",
        floor="2F-3F",
        module=matrix,
        goals=("basis", "energy", "metric", "gain"),
        answer_formats={
            "prediction": {
                "type": "enum",
                "values": ["diagonal", "jordan", "contractive", "transient", "lyapunov"],
            },
            "witness": {"type": "action", "ops": ["basis", "metric", "gain"]},
        },
        supported_edits=("change_entry", "change_goal", "change_off_diagonal"),
        witness_ops=("basis", "metric", "gain"),
        scopes=("given_problem",),
    ),
    DomainEntry(
        task=farkas.TASK,
        domain_id="duality_farkas",
        title="对偶择一：报价套利与管网最小割",
        floor="3F",
        module=farkas,
        goals=("arbitrage_or_measure", "flow_or_cut"),
        answer_formats={
            "prediction": {
                "type": "enum",
                "values": ["no_arbitrage", "arbitrage", "feasible_flow", "cut_blocked"],
            },
            "witness": {"type": "action", "ops": ["measure", "arbitrage", "flow", "cut"]},
        },
        supported_edits=("change_price", "change_capacity", "change_target_flow"),
        witness_ops=("measure", "arbitrage", "flow", "cut"),
        scopes=("given_problem",),
    ),
    DomainEntry(
        task=inequality.TASK,
        domain_id="inequality_tightness",
        title="不等式紧性、等号冲突与缩放探底",
        floor="3F",
        module=inequality,
        goals=("tightness", "decide"),
        answer_formats={
            "prediction": {
                "type": "enum",
                "values": ["tight", "strict_gap", "counterexample", "valid"],
            },
            "witness": {"type": "action", "ops": ["sos", "counterexample"]},
        },
        supported_edits=("change_lhs", "change_rhs", "change_goal", "change_assumption"),
        witness_ops=("sos", "counterexample"),
        scopes=("given_problem",),
    ),
)

DOMAIN_BY_TASK: dict[str, DomainEntry] = {d.task: d for d in DOMAIN_ENTRIES}
DOMAIN_BY_ID: dict[str, DomainEntry] = {d.domain_id: d for d in DOMAIN_ENTRIES}


def get_domain(task: str) -> DomainEntry:
    require(isinstance(task, str) and task in DOMAIN_BY_TASK, "unknown_task", f"unsupported task: {task!r}")
    return DOMAIN_BY_TASK[task]


def parse_public(public: dict) -> tuple[DomainEntry, object, dict]:
    """Strictly parse a public-only problem dict, rejecting floats and stray non-public keys."""
    require(isinstance(public, dict), "invalid_problem", "public problem must be an object")
    reject_floats(public, "public")
    task = public.get("task")
    entry = get_domain(task)
    try:
        parsed = entry.module.parse(public)
    except lab_core.Reject as exc:
        raise GymError("invalid_problem", str(exc)) from exc
    return entry, parsed, parsed.public()


def extract_conclusion_and_scope(entry: DomainEntry, parsed, record: dict) -> tuple[dict, str]:
    """Normalize a verified `{action, proof}` record into explicit `(conclusion, scope)`.

    Preserves domain-specific distinctions:
    - `affine_orbit/v1`: reports actual computed term `value` and step count `N` (never collapses to mere `recoverable`).
    - `time_observation/v1`: separates `finite_horizon` vs `all_time` unobservability.
    - `inequality_tightness/v1`: separates `tight`, `strict_gap`, `valid` (with `gap` & `equality_point`), `counterexample`,
      plus certified relaxation traceback analysis (`conflict_status`, `conflict_step`, `unreachable_steps`).
    """
    src = record["proof"]["source"]
    if entry.task == affine.TASK:
        fixed_pt = None
        if parsed.a != 1:
            fixed_pt = str(Q(parsed.b) / (Q(1) - Q(parsed.a)))
        conclusion = {
            "kind": "evaluated_term",
            "value": src["value"],
            "N": src["N"],
            "has_fixed_point": bool(src["fixed_point_exists"]),
            "unique_fixed_point": parsed.a != 1,
            "fixed_point": fixed_pt,
            "method": record["action"].get("op"),
        }
        return conclusion, "given_problem"

    if entry.task == observation.TASK:
        kind = src["kind"]
        conclusion = {"kind": kind}
        if kind == "recoverable":
            conclusion["value"] = src["value"]
        return conclusion, "given_readings"

    if entry.task == temporal.TASK:
        kind = src["kind"]
        raw_scope = src.get("scope")
        if raw_scope == "all_time":
            scope = "all_time"
        elif raw_scope == "finite" or kind == "ambiguous":
            scope = "finite_horizon"
        else:
            scope = "given_readings"
        conclusion = {"kind": kind}
        if kind == "recoverable":
            conclusion["value"] = src["value"]
        if scope == "all_time":
            conclusion["permanent_unobservable"] = True
        elif kind == "ambiguous":
            conclusion["permanent_unobservable"] = False
        return conclusion, scope

    if entry.task == matrix.TASK:
        kind = src["kind"]
        conclusion = {"kind": kind, "goal": parsed.goal}
        for k in ("ratio", "k", "eigenvalues", "spectral_stable", "trace", "det"):
            if k in src:
                conclusion[k] = src[k]
        return conclusion, "given_problem"

    if entry.task == farkas.TASK:
        kind = src["kind"]
        conclusion = {"kind": kind, "skin": parsed.skin}
        for k in ("cost", "state_payoffs", "net_outflow", "cut", "cut_capacity"):
            if k in src:
                conclusion[k] = src[k]
        return conclusion, "given_problem"

    if entry.task == inequality.TASK:
        kind = src["kind"]
        conclusion = {
            "kind": kind,
            "goal": parsed.goal,
            "gap": src.get("gap"),
            "equality_point": src.get("equality_point"),
            "equality_attained": (
                True if src.get("equality_point") is not None
                else (False if kind in ("strict_gap", "counterexample") or (src.get("gap") is not None and Q(src["gap"]) > 0) else None)
            ),
        }
        if kind == "counterexample":
            conclusion["point"] = src["point"]
            conclusion["lhs_value"] = src["lhs_value"]
            conclusion["rhs_value"] = src["rhs_value"]
        if "relaxations" in record["action"]:
            tb_full = inequality.analyze_traceback(
                parsed,
                record["action"]["relaxations"],
                Q(src["gap"]),
            )
            conclusion["traceback"] = {
                "conflict_step": tb_full["conflict_step"],
                "conflict_status": tb_full["conflict_status"],
                "unreachable_steps": tb_full["unreachable_steps"],
                "prefix_witness": tb_full["prefix_witness"],
                "pruned_outputs": tb_full["pruned_outputs"],
            }
        return conclusion, "given_problem"

    raise GymError("unknown_task", entry.task)


def answer_format_for(entry: DomainEntry, parsed) -> dict:
    """Return concrete learner-facing answer format without leaking the true conclusion."""
    if entry.task == farkas.TASK:
        vals = ["no_arbitrage", "arbitrage"] if parsed.skin == "arbitrage" else ["feasible_flow", "cut_blocked"]
        return {"kind": "enum", "values": vals, "skin": parsed.skin}
    if entry.task == matrix.TASK:
        by_goal = {
            "basis": ["diagonal", "jordan"],
            "energy": ["contractive", "transient"],
            "metric": ["lyapunov"],
            "gain": ["transient"],
        }
        return {"kind": "enum", "values": by_goal[parsed.goal], "goal": parsed.goal}
    if entry.task == inequality.TASK:
        vals = ["tight", "strict_gap", "counterexample"] if parsed.goal == "tightness" else ["valid", "counterexample"]
        return {"kind": "enum", "values": vals, "goal": parsed.goal}
    if entry.task == affine.TASK:
        return {"kind": "exact_rational", "field": "Q", "asks": ["value", "fixed_point_if_any"]}
    return {"kind": "enum", "values": ["recoverable", "ambiguous", "inconsistent"]}
