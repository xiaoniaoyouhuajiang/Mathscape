"""Decoupled Generators for `gym/1`.

Generators ONLY produce `CandidateGroup` objects (`public` inputs + contrast metadata +
semantic deduplication keys). They NEVER certify mathematical conclusions, issue Gate A
receipts, or execute untrusted code strings.

Every generator uses deterministic per-index RNG (`derive_index_seed`) so paginated
sampling `(start, count)` produces identical candidates regardless of batch splitting.
"""
from fractions import Fraction as Q
from random import Random

from ..discovery.linear import basis
from ..domains.observation import Problem, dot
from ..lab import affine, observation
from ..lab.v2 import materials as v2_materials, temporal
from ..lab.v3 import matrix
from ..lab.v4 import farkas, inequality
from .contracts import (
    GymError,
    canonical_digest,
    derive_index_seed,
    parse_seed,
    reject_floats,
    require,
)
from .domains import parse_public

FORBIDDEN_CODE_KEYS = frozenset({
    "code",
    "script",
    "python",
    "python_code",
    "generator_code",
    "source_code",
    "exec",
    "eval",
    "module",
    "import",
    "shell",
})


def _reject_code_injection(obj, path: str = "params") -> None:
    if isinstance(obj, dict):
        for k, v in obj.items():
            if isinstance(k, str) and k.lower() in FORBIDDEN_CODE_KEYS:
                raise GymError("code_forbidden", f"executable field forbidden at {path}.{k}")
            _reject_code_injection(v, f"{path}.{k}")
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            _reject_code_injection(v, f"{path}[{i}]")


def _make_group(
    *,
    generator_ref: str,
    domain_task: str,
    seed_str: str,
    candidate_index: int,
    publics: list[dict],
    contrast_spec: dict,
    features: dict,
) -> dict:
    require(1 <= len(publics) <= 8, "invalid_group_size")
    normalized = []
    for idx, pub in enumerate(publics):
        entry, _, clean = parse_public(pub)
        require(entry.task == domain_task, "domain_task_mismatch")
        normalized.append({
            "item_id": f"item_{idx + 1}",
            "public": clean,
        })
    semantic_key = canonical_digest({
        "domain_task": domain_task,
        "publics": [it["public"] for it in normalized],
    })
    group_id = f"{generator_ref.replace(':', '_').replace('/', '_').replace('@', '_v')}_s{seed_str}_i{candidate_index}"
    return {
        "schema": "gym-candidate-group/1",
        "group_id": group_id,
        "domain_task": domain_task,
        "generator_ref": generator_ref,
        "seed": seed_str,
        "candidate_index": candidate_index,
        "items": normalized,
        "contrast_spec": contrast_spec,
        "features": features,
        "semantic_key": semantic_key,
    }


def _gen_linear_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"mode"}
    require(set(params) <= allowed, "invalid_params")
    mode = params.get("mode", "auto")
    require(mode in ("auto", "combination", "redundancy", "tall", "triad"), "invalid_params")

    rng = Random(derive_index_seed(seed_int, idx, "builtin:linear_observation/twin@1"))
    modes = ("combination", "redundancy", "tall", "triad")
    chosen = modes[idx % len(modes)] if mode == "auto" else mode

    if chosen == "triad":
        # 5-vertex indirect sign-flip triad: single remote edge controls
        # recoverable vs ambiguous vs inconsistent!
        edges = [(0, 1), (1, 2), (2, 3), (2, 4), (3, 4)]
        state = [rng.randint(1, 9) for _ in range(5)]
        base_y = [state[a] + state[b] for a, b in edges]
        delta = rng.choice([1, 2, -1])
        target = [1, 0, 1, 0, 0]
        publics = []
        for sgn, dy in ((1, 0), (-1, 0), (-1, delta)):
            A = [[int(j == a) + (sgn if k == 4 else 1) * int(j == b) for j in range(5)]
                 for k, (a, b) in enumerate(edges)]
            y = [base_y[k] if k < 4 else state[3] + sgn * state[4] + dy for k in range(5)]
            publics.append(Problem(A, y, target).public())
        return _make_group(
            generator_ref="builtin:linear_observation/twin@1",
            domain_task=observation.TASK,
            seed_str=seed_str,
            candidate_index=idx,
            publics=publics,
            contrast_spec={"kind": "remote_edge_triad", "changed_row": 4, "branch_count": 3},
            features={"variables": 5, "equations": 5, "mode": "triad"},
        )

    x = rng.sample(range(1, 9), 4)
    delta = rng.choice([-2, -1, 1, 2])
    path = ((1, 1, 0, 0), (0, 1, 1, 0), (0, 0, 1, 1))
    ends = (1, 0, 0, 1)
    other = (1, 0, 1, 0)
    a_var = basis(4, 0)

    if chosen == "combination":
        publics = [v2_materials.pair_input(path, x, c) for c in (ends, other)]
        spec = {"kind": "combination", "changed_field": "c", "branch_count": 2}
    elif chosen == "redundancy":
        publics = [v2_materials.pair_input(path + (ends,), x, a_var, d) for d in (0, delta)]
        spec = {"kind": "redundancy", "changed_field": "y", "branch_count": 2}
    else:
        base = path + (other,)
        publics = [
            v2_materials.pair_input(base, x, a_var),
            v2_materials.pair_input(base + (ends,), x, a_var, delta),
        ]
        spec = {"kind": "tall", "changed_field": "A,y", "branch_count": 2}

    return _make_group(
        generator_ref="builtin:linear_observation/twin@1",
        domain_task=observation.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec=spec,
        features={"variables": 4, "equations": len(publics[0]["A"]), "mode": chosen},
    )


def _gen_affine_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"mode"}
    require(set(params) <= allowed, "invalid_params")
    mode = params.get("mode", "auto")
    require(mode in ("auto", "drift_vs_translate", "zero_vs_drift"), "invalid_params")

    rng = Random(derive_index_seed(seed_int, idx, "builtin:affine_orbit/twin@1"))
    chosen = ("drift_vs_translate", "zero_vs_drift")[idx % 2] if mode == "auto" else mode
    start = rng.randint(-5, 7)
    step = rng.choice([-4, -3, -2, 2, 3, 4])
    n_steps = rng.randint(5, 11)

    if chosen == "zero_vs_drift":
        publics = [affine.Orbit(1, 1, b, start, n_steps).public() for b in (0, step)]
    else:
        mult = rng.choice([2, 3])
        publics = [
            affine.Orbit(1, 1, step, start, n_steps).public(),
            affine.Orbit(1, mult, step, start, n_steps).public(),
        ]
    return _make_group(
        generator_ref="builtin:affine_orbit/twin@1",
        domain_task=affine.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={"kind": chosen, "branch_count": 2},
        features={"steps": n_steps, "mode": chosen},
    )


def _gen_time_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"horizon"}
    require(set(params) <= allowed, "invalid_params")
    horizon = params.get("horizon", 1 if idx % 2 == 0 else 2)
    require(type(horizon) is int and horizon in (1, 2), "invalid_params")

    sub_seed = derive_index_seed(seed_int, idx, "builtin:time_observation/twin@1")
    publics = v2_materials.dynamic_pair(sub_seed, horizon)
    return _make_group(
        generator_ref="builtin:time_observation/twin@1",
        domain_task=temporal.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={"kind": "dynamic_transition_flip", "horizon": horizon, "branch_count": 2},
        features={"variables": 4, "rounds": horizon + 1},
    )


def _gen_matrix_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"kind"}
    require(set(params) <= allowed, "invalid_params")
    kind = params.get("kind", "auto")
    require(kind in ("auto", "jordan", "transient", "cascade_metric"), "invalid_params")

    rng = Random(derive_index_seed(seed_int, idx, "builtin:matrix_orbit/twin@1"))
    chosen = ("jordan", "transient", "cascade_metric")[idx % 3] if kind == "auto" else kind

    if chosen == "jordan":
        c_j = rng.choice((1, 2))
        publics = [
            matrix.parse({"task": matrix.TASK, "field": "Q", "M": [[2, d, 1], [0, 2, -1], [0, 0, 1]], "goal": "basis"}).public()
            for d in (0, c_j)
        ]
    elif chosen == "transient":
        burst = rng.choice((8, 9, 10))
        publics = [
            matrix.parse({"task": matrix.TASK, "field": "Q", "M": [["3/4", d], [0, "1/2"]], "goal": "energy", "tau": 100, "limit": 8}).public()
            for d in (0, burst)
        ]
    else:
        cascade = rng.choice((3, 4, 5))
        publics = [
            matrix.parse({"task": matrix.TASK, "field": "Q", "M": [["1/2", d, 0], [0, "1/2", cascade], [0, 0, "1/2"]], "goal": "metric"}).public()
            for d in (0, cascade)
        ]

    return _make_group(
        generator_ref="builtin:matrix_orbit/twin@1",
        domain_task=matrix.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={"kind": chosen, "branch_count": 2},
        features={"dimension": len(publics[0]["M"]), "goal": publics[0]["goal"], "kind": chosen},
    )


def _gen_duality_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"skin", "hi_bridge", "hi_price"}
    require(set(params) <= allowed, "invalid_params")
    skin = params.get("skin", "auto")
    require(skin in ("auto", "arbitrage", "flow"), "invalid_params")

    rng = Random(derive_index_seed(seed_int, idx, "builtin:duality_farkas/twin@1"))
    chosen = ("arbitrage", "flow")[idx % 2] if skin == "auto" else skin

    if chosen == "arbitrage":
        hi_price = params.get("hi_price", rng.choice(("51/100", "52/100", "53/100")))
        publics = [
            farkas.parse({
                "task": farkas.TASK, "field": "Q", "skin": "arbitrage",
                "payoffs": [["1", "1", "1", "1"], ["3", "2", "1", "0"], ["1", "0", "1", "2"]],
                "prices": ["1", "3/2", pr],
            }).public()
            for pr in (hi_price, "1/2")
        ]
        return _make_group(
            generator_ref="builtin:duality_farkas/twin@1",
            domain_task=farkas.TASK,
            seed_str=seed_str,
            candidate_index=idx,
            publics=publics,
            contrast_spec={"kind": "quant", "skin": "arbitrage", "branch_count": 2},
            features={"skin": "arbitrage", "assets": 3, "states": 4},
        )

    hi_bridge = params.get("hi_bridge", rng.choice((2, 3)))
    require(type(hi_bridge) is int and 2 <= hi_bridge <= 6, "invalid_params")
    low_bridge = hi_bridge - 1
    flow_side = 2 * hi_bridge
    flow_target = 3 * hi_bridge
    publics = [
        farkas.parse({
            "task": farkas.TASK, "field": "Q", "skin": "flow",
            "n": 4, "source": 0, "sink": 3, "target": str(flow_target),
            "edges": [
                [0, 1, str(flow_side)],
                [0, 2, str(hi_bridge)],
                [1, 2, str(br)],
                [1, 3, str(hi_bridge)],
                [2, 3, str(flow_side)],
            ],
        }).public()
        for br in (hi_bridge, low_bridge)
    ]
    return _make_group(
        generator_ref="builtin:duality_farkas/twin@1",
        domain_task=farkas.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={"kind": "network", "skin": "flow", "branch_count": 2},
        features={"skin": "flow", "nodes": 4, "target": str(flow_target)},
    )


def _gen_inequality_twin(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    allowed = {"kind", "shift"}
    require(set(params) <= allowed, "invalid_params")
    kind = params.get("kind", "auto")
    require(kind in ("auto", "conflict", "probe"), "invalid_params")

    rng = Random(derive_index_seed(seed_int, idx, "builtin:inequality_tightness/twin@1"))
    chosen = ("conflict", "probe")[idx % 2] if kind == "auto" else kind

    if chosen == "conflict":
        shift = params.get("shift", rng.choice((2, 3)))
        require(type(shift) is int and 2 <= shift <= 5, "invalid_params")
        publics = [
            inequality.parse({
                "task": inequality.TASK, "field": "Q", "vars": ["a", "b"], "domain": "R_>=0",
                "assumptions": [{"kind": "eq", "poly": "a + b - 2"}],
                "lhs": f"a^2 + b^2 + (a - {s_val})^2", "rhs": "2", "goal": "tightness",
            }).public()
            for s_val in (1, shift)
        ]
        return _make_group(
            generator_ref="builtin:inequality_tightness/twin@1",
            domain_task=inequality.TASK,
            seed_str=seed_str,
            candidate_index=idx,
            publics=publics,
            contrast_spec={"kind": "conflict", "shift": shift, "branch_count": 2},
            features={"kind": "conflict", "shift": shift, "vars": 2},
        )

    publics = [
        inequality.parse({
            "task": inequality.TASK, "field": "Q", "vars": ["a", "b"], "domain": "R_>=0",
            "assumptions": [],
            "lhs": lhs_expr, "rhs": "2*a^2*b + 2*a*b^2", "goal": "tightness",
        }).public()
        for lhs_expr in ("a^4 + b^4 + 2*a*b", "a^4 + b^4 + 2*a^2*b^2")
    ]
    return _make_group(
        generator_ref="builtin:inequality_tightness/twin@1",
        domain_task=inequality.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={"kind": "probe", "branch_count": 2},
        features={"kind": "probe", "vars": 2},
    )


def _gen_recipe_sign_graph(seed_int: int, seed_str: str, idx: int, params: dict) -> dict:
    """Bounded declarative recipe generator for 2C research experiments.

    Accepts ONLY declarative integers/edge lists/sign mutations (zero executable code).
    """
    allowed = {"n", "edges", "target", "mutate_edge_index", "branches"}
    require(set(params) <= allowed, "invalid_params")
    n = params.get("n", 5)
    require(type(n) is int and 3 <= n <= 7, "invalid_params", "n must be in 3..7")
    edges = params.get("edges", [[0, 1, 1], [1, 2, 1], [2, 3, 1], [2, 4, 1], [3, 4, 1]])
    require(isinstance(edges, list) and n - 1 <= len(edges) <= 10, "invalid_params", "invalid edge count")
    parsed_edges = []
    for e in edges:
        require(isinstance(e, list) and len(e) == 3, "invalid_params", "edge must be [u, v, sign]")
        u, v, sgn = e
        require(type(u) is int and type(v) is int and 0 <= u < n and 0 <= v < n and u != v, "invalid_params")
        require(type(sgn) is int and sgn in (-1, 1), "invalid_params")
        parsed_edges.append((u, v, sgn))

    target = params.get("target", [1, 0, 1] + [0] * (n - 3))
    require(isinstance(target, list) and len(target) == n and all(type(t) is int and abs(t) <= 3 for t in target),
            "invalid_params", "invalid target vector")
    require(any(t != 0 for t in target), "invalid_params", "zero target vector")

    mut_idx = params.get("mutate_edge_index", len(parsed_edges) - 1)
    require(type(mut_idx) is int and 0 <= mut_idx < len(parsed_edges), "invalid_params")

    branches = params.get("branches", [
        {"sign": 1, "delta": 0},
        {"sign": -1, "delta": 0},
        {"sign": -1, "delta": 1},
    ])
    require(isinstance(branches, list) and 1 <= len(branches) <= 4, "invalid_params")
    parsed_branches = []
    for br in branches:
        require(isinstance(br, dict) and set(br) <= {"sign", "delta"}, "invalid_params")
        sgn = br.get("sign", 1)
        dy = br.get("delta", 0)
        require(type(sgn) is int and sgn in (-1, 1) and type(dy) is int and abs(dy) <= 5, "invalid_params")
        parsed_branches.append((sgn, dy))

    rng = Random(derive_index_seed(seed_int, idx, "recipe:linear_observation/sign_graph@1"))
    state = [rng.randint(1, 9) for _ in range(n)]

    publics = []
    for sgn, dy in parsed_branches:
        A, y = [], []
        for k, (u, v, base_sgn) in enumerate(parsed_edges):
            use_sgn = sgn if k == mut_idx else base_sgn
            row = [0] * n
            row[u] = 1
            row[v] = use_sgn
            A.append(row)
            y.append(state[u] + use_sgn * state[v] + (dy if k == mut_idx else 0))
        publics.append(Problem(A, y, target).public())

    return _make_group(
        generator_ref="recipe:linear_observation/sign_graph@1",
        domain_task=observation.TASK,
        seed_str=seed_str,
        candidate_index=idx,
        publics=publics,
        contrast_spec={
            "kind": "declarative_sign_graph",
            "mutated_edge_index": mut_idx,
            "branch_count": len(publics),
        },
        features={"variables": n, "equations": len(parsed_edges), "declarative_recipe": True},
    )


GENERATOR_SPECS: list[tuple[dict, object]] = [
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:linear_observation/twin@1",
            "version": "1.0.0",
            "domain_task": observation.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {"mode": {"enum": ["auto", "combination", "redundancy", "tall", "triad"]}},
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "1F/2F linear observation twins and 5-vertex indirect sign-flip triads.",
        },
        _gen_linear_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:affine_orbit/twin@1",
            "version": "1.0.0",
            "domain_task": affine.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {"mode": {"enum": ["auto", "drift_vs_translate", "zero_vs_drift"]}},
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "1F affine recurrence drift vs fixed-point translation twins.",
        },
        _gen_affine_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:time_observation/twin@1",
            "version": "1.0.0",
            "domain_task": temporal.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {"horizon": {"type": "integer", "enum": [1, 2]}},
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "2F multi-round transition observation twins (recoverable vs all-time unobservable).",
        },
        _gen_time_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:matrix_orbit/twin@1",
            "version": "1.0.0",
            "domain_task": matrix.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {"kind": {"enum": ["auto", "jordan", "transient", "cascade_metric"]}},
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "2F/3F matrix orbit Jordan, non-normal transient blow-up, and Lyapunov metric twins.",
        },
        _gen_matrix_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:duality_farkas/twin@1",
            "version": "1.0.0",
            "domain_task": farkas.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {
                    "skin": {"enum": ["auto", "arbitrage", "flow"]},
                    "hi_bridge": {"type": "integer", "minimum": 2, "maximum": 6},
                    "hi_price": {"type": "string"},
                },
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "3F Farkas duality twins (Quant arbitrage & network max-flow/min-cut).",
        },
        _gen_duality_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "builtin:inequality_tightness/twin@1",
            "version": "1.0.0",
            "domain_task": inequality.TASK,
            "kind": "builtin",
            "param_schema": {
                "type": "object",
                "properties": {
                    "kind": {"enum": ["auto", "conflict", "probe"]},
                    "shift": {"type": "integer", "minimum": 2, "maximum": 5},
                },
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "3F inequality tightness twins (equality collision / domain unreachability & scaling probes).",
        },
        _gen_inequality_twin,
    ),
    (
        {
            "schema": "gym-generator/1",
            "generator_ref": "recipe:linear_observation/sign_graph@1",
            "version": "1.0.0",
            "domain_task": observation.TASK,
            "kind": "declarative_recipe",
            "param_schema": {
                "type": "object",
                "properties": {
                    "n": {"type": "integer", "minimum": 3, "maximum": 7},
                    "edges": {"type": "array"},
                    "target": {"type": "array"},
                    "mutate_edge_index": {"type": "integer", "minimum": 0},
                    "branches": {"type": "array"},
                },
                "additionalProperties": False,
            },
            "required_capabilities": [],
            "supports_cursor": True,
            "determinism": "seed_and_index",
            "description": "Bounded declarative sign-graph recipe for research exploration without executable code.",
        },
        _gen_recipe_sign_graph,
    ),
]

GENERATORS_BY_REF: dict[str, tuple[dict, object]] = {
    spec["generator_ref"]: (spec, fn) for spec, fn in GENERATOR_SPECS
}


def list_generators(domain_task: str | None = None) -> list[dict]:
    return [
        spec for spec, _ in GENERATOR_SPECS
        if domain_task is None or spec["domain_task"] == domain_task
    ]


def sample_candidates(
    *,
    generator_ref: str,
    params: dict | None,
    seed,
    start: int = 0,
    count: int = 4,
    limits: dict | None = None,
) -> dict:
    """Deterministically sample a bounded batch of `CandidateGroup` objects.

    Strictly rejects executable code fields and enforces candidate count bounds.
    """
    require(isinstance(generator_ref, str) and generator_ref in GENERATORS_BY_REF,
            "unknown_generator", f"unknown generator_ref: {generator_ref!r}")
    params = {} if params is None else params
    require(isinstance(params, dict), "invalid_params", "params must be an object")
    _reject_code_injection(params, "params")
    reject_floats(params, "params")

    seed_int, seed_str = parse_seed(seed)
    require(type(start) is int and 0 <= start <= 1_000_000, "invalid_cursor", "start must be in 0..1_000_000")
    require(type(count) is int and 1 <= count <= 64, "invalid_count", "count must be in 1..64")

    limits = {} if limits is None else limits
    require(isinstance(limits, dict), "invalid_limits")
    max_attempts = limits.get("max_attempts", count)
    require(type(max_attempts) is int and 1 <= max_attempts <= 256, "invalid_limits")

    _, fn = GENERATORS_BY_REF[generator_ref]
    groups = []
    attempted = 0
    rejected = 0
    rejection_counts: dict[str, int] = {}
    cursor = start

    while len(groups) < count and attempted < max_attempts:
        attempted += 1
        try:
            group = fn(seed_int, seed_str, cursor, params)
            groups.append(group)
        except GymError as exc:
            rejected += 1
            rejection_counts[exc.code] = rejection_counts.get(exc.code, 0) + 1
        cursor += 1

    return {
        "schema": "gym-sample-batch/1",
        "generator_ref": generator_ref,
        "seed": seed_str,
        "start": start,
        "next_cursor": cursor,
        "attempted": attempted,
        "accepted": len(groups),
        "rejected": rejected,
        "rejection_counts": rejection_counts,
        "groups": groups,
    }
