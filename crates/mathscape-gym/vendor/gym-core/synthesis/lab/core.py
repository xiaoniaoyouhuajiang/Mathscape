"""The only inputs to a proposer are a public problem and an action grammar."""
from dataclasses import dataclass
import json
from typing import Protocol

from ..domains.observation import rational
from ..experiment import encode


class Reject(ValueError):
    """A stable, non-sensitive reason for rejecting a candidate."""


def need(condition, reason):
    if not condition:
        raise Reject(reason)


def strict_json(text):
    def unique(pairs):
        obj = dict(pairs)
        need(len(obj) == len(pairs), "duplicate_key")
        return obj

    def nonfinite(_):
        raise Reject("nonfinite")

    try:
        return json.loads(text, object_pairs_hook=unique, parse_constant=nonfinite)
    except Reject:
        raise
    except (ValueError, RecursionError, OverflowError) as exc:
        raise Reject("invalid_json") from exc


def fields(obj, *names):
    need(type(obj) is dict and set(obj) == set(names), "invalid_fields")


def number(value):
    need(type(value) in (int, str) and len(str(value)) <= 20, "invalid_number")
    try:
        return rational(value)
    except ValueError as exc:
        raise Reject("invalid_number") from exc


class Domain(Protocol):
    TASK: str
    GRAMMAR: dict

    def parse(self, public: dict): ...
    def actions(self, problem): ...
    def construct(self, problem, action: dict) -> dict: ...
    def verify(self, problem, action: dict, proof: dict) -> None: ...
    def statement(self, problem) -> str: ...
    def hints(self, problem, record: dict) -> list[str]: ...
    def review(self, pair: list[dict]) -> str: ...


def domain(public) -> Domain:
    from . import affine, observation
    from .v2 import temporal
    from .v3 import matrix
    from .v4 import farkas, inequality
    need(type(public) is dict, "invalid_problem")
    for d in (observation, affine, temporal, matrix, farkas, inequality):
        if public.get("task") == d.TASK:
            return d
    raise Reject("unknown_task")


def inspect(public):
    d = domain(public)
    p = d.parse(public)
    return d, p


def prove(public, action):
    d, p = inspect(public)
    need(type(action) is dict, "invalid_action")
    evidence = d.construct(p, action)
    record = {"action": action, "proof": evidence}
    check(public, record)
    return record


def check(public, record):
    d, p = inspect(public)
    fields(record, "action", "proof")
    need(type(record["action"]) is dict and type(record["proof"]) is dict, "invalid_record")
    d.verify(p, record["action"], record["proof"])


def blind(public):
    """Re-solve from a JSON-only handoff. No recipe, selector or hidden proof."""
    public = strict_json(encode(public))
    d, p = inspect(public)
    for action in d.actions(p):
        try:
            return prove(public, action)
        except Reject:
            continue
    raise Reject("unsolved")


@dataclass(frozen=True)
class Pair:
    questions: tuple[dict, dict]
    records: tuple[dict, dict]
    metrics: dict
    structure: str

    def sides(self):
        return [{"public": q, **r} for q, r in zip(self.questions, self.records)]
