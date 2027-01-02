# `gym/1` Protocol & Core Changelog

## `0.1.0` (`gym/1`, policy `gate-a/1`)

- Fixed all 4 verified `rdtx-lab/v4` defects while freezing original sources in `lab/legacy_v4/` so all 6 historical frozen packets replay byte-for-byte:
  1. `lab/v4/lessons.py:conflict_review` now binds dynamic shift/SOS/traceback facts instead of hardcoding `shift=2` (`(a-2)^2`, `(2, 0)`), and distinguishes step-2 individual domain unreachability (`shift=3`) from two-step collision (`shift=2`).
  2. `lab/v4/pose.py` no longer promises an equality point when `goal == "decide"` produces `valid` with strict positive `gap > 0`.
  3. `lab/v4/inequality.py` adds exact rational Phase-I Simplex feasibility checks (`_linear_feasible`, `analyze_traceback`) so `conflict_step` is certified only when prefix `1..k-1` is jointly feasible and prefix `1..k` is empty; arbitrary valid `sample_equal` points can never alter the certified conflict step.
  4. `lab/v4/materials.py` dynamically computes `source_out_cap` and `sink_in_cap` from actual network edges (fixing `seed=0, 4, 6, 9` where capacity is `9`, not hardcoded `6`).
- Introduced decoupled `synthesis.gym` core:
  - `contracts.py`: canonical raw-byte SHA-256 (`sha256:<64 hex>`), strict JSON parsing (rejecting duplicate keys and non-finite floats), exact rational normalization, u64 decimal seeds, per-index deterministic RNG, truthful `RuntimeManifest`.
  - `domains.py`: 6-domain registry (`linear_observation/v1`, `affine_orbit/v1`, `time_observation/v1`, `matrix_orbit/v1`, `duality_farkas/v1`, `inequality_tightness/v1`) preserving affine exact `value` and time `finite_horizon` vs `all_time` scope.
  - `generators.py`: 6 built-in twin/triad generators + 1 bounded declarative recipe (`recipe:linear_observation/sign_graph@1`), cursor-paginated deterministic sampling, strict `code_forbidden` rejection.
  - `verifiers.py`: independent `solve_public`, `verify_witness` (rejecting a witness never disproves proposition), `judge_submission`, 5-stage anti-jargon `build_review` with dynamic `fact_id` bindings and `unlock_dependencies`, separated `ReaderPacket`/`TeacherPacket` compiler, and 5-way Gate A consistency checker.
  - `worker.py`: single-line UTF-8 JSON-RPC 2.0 resident worker (`gym.hello`, `gym.sample`, `gym.solve`, `gym.verify`, `gym.review`, `gym.judge`) with stdout isolation and strict frame-size enforcement (`-32001`, never truncating certificates).
  - `distribution.py` + `schemas/gym_v1.schema.json`: self-contained core manifest (`mathscape-gym-core`) and JSON Schema Draft 2020-12 contract.
