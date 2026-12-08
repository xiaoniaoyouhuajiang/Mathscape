/**
 * Pure TypeScript 3D linear/affine evaluation helpers for `vector_space_3d`
 * (Proposal 1 Slice 2b).
 *
 * Zero DOM, zero WebGL, zero `eval`: every dynamic vector, point, and scalar
 * readout is evaluated deterministically as `base + sum(param_value * delta)`.
 */
import type { HighlightTone, ScenePrediction } from "./scene-card";

export type Vec3 = [number, number, number];

export interface ParameterStop {
  value: number;
  label: string;
}

export interface SceneParameter {
  id: string;
  label: string;
  min: number;
  max: number;
  step: number;
  default: number;
  stops?: ParameterStop[];
}

export interface VectorParamTerm {
  param_id: string;
  delta: Vec3;
}

export interface ScalarParamTerm {
  param_id: string;
  coeff: number;
}

export interface SpacePlane3d {
  id: string;
  label: string;
  normal: Vec3;
  point?: Vec3;
  extent?: number;
  tone?: HighlightTone;
}

export interface SpaceVector3d {
  id: string;
  label: string;
  origin?: Vec3;
  origin_terms?: VectorParamTerm[];
  base: Vec3;
  terms?: VectorParamTerm[];
  tone?: HighlightTone;
  dashed?: boolean;
  show_trail?: boolean;
  note?: string | null;
}

export interface SpacePoint3d {
  id: string;
  label: string;
  position: Vec3;
  terms?: VectorParamTerm[];
  tone?: HighlightTone;
  note?: string | null;
}

export interface VectorReadout3d {
  label: string;
  base: number;
  terms?: ScalarParamTerm[];
  tone?: HighlightTone;
}

export interface CameraPreset3d {
  position: Vec3;
  target?: Vec3;
}

export interface VectorSpace3dBody {
  kind: "vector_space_3d";
  params?: SceneParameter[];
  planes?: SpacePlane3d[];
  vectors: SpaceVector3d[];
  points?: SpacePoint3d[];
  readouts?: VectorReadout3d[];
  predict?: ScenePrediction | null;
  camera?: CameraPreset3d | null;
  axis_labels?: [string, string, string] | null;
}

export function defaultParamValues(params: readonly SceneParameter[] | undefined): Record<string, number> {
  const out: Record<string, number> = {};
  for (const param of params ?? []) {
    out[param.id] = param.default;
  }
  return out;
}

export function evaluateVec3(
  base: Vec3,
  terms: readonly VectorParamTerm[] | undefined,
  paramValues: Readonly<Record<string, number>>,
): Vec3 {
  let x = base[0];
  let y = base[1];
  let z = base[2];
  for (const term of terms ?? []) {
    const val = paramValues[term.param_id] ?? 0;
    x += val * term.delta[0];
    y += val * term.delta[1];
    z += val * term.delta[2];
  }
  return [x, y, z];
}

export function evaluateScalar(
  base: number,
  terms: readonly ScalarParamTerm[] | undefined,
  paramValues: Readonly<Record<string, number>>,
): number {
  let acc = base;
  for (const term of terms ?? []) {
    const val = paramValues[term.param_id] ?? 0;
    acc += val * term.coeff;
  }
  return acc;
}

export function addVec3(a: Vec3, b: Vec3): Vec3 {
  return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
}

export function normVec3(v: Vec3): number {
  return Math.hypot(v[0], v[1], v[2]);
}

export function normalizeVec3(v: Vec3): Vec3 {
  const n = normVec3(v);
  if (n < 1e-12) return [0, 0, 1];
  return [v[0] / n, v[1] / n, v[2] / n];
}

/**
 * Returns two orthonormal tangent vectors `(u, w)` spanning the plane orthogonal to `normal`.
 */
export function planeBasis3d(normal: Vec3): { n: Vec3; u: Vec3; w: Vec3 } {
  const n = normalizeVec3(normal);
  // Pick a helper vector not parallel to `n`.
  const helper: Vec3 = Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0];
  // u = normalize(helper × n)
  const ux = helper[1] * n[2] - helper[2] * n[1];
  const uy = helper[2] * n[0] - helper[0] * n[2];
  const uz = helper[0] * n[1] - helper[1] * n[0];
  const u = normalizeVec3([ux, uy, uz]);
  // w = n × u
  const wx = n[1] * u[2] - n[2] * u[1];
  const wy = n[2] * u[0] - n[0] * u[2];
  const wz = n[0] * u[1] - n[1] * u[0];
  const w = normalizeVec3([wx, wy, wz]);
  return { n, u, w };
}

/**
 * Computes the `[start, end]` tips of a vector's 1D affine trajectory when its
 * first referenced parameter sweeps `[min, max]`.
 */
export function sampleVectorTrail(
  vec: SpaceVector3d,
  params: readonly SceneParameter[] | undefined,
  paramValues: Readonly<Record<string, number>>,
): [Vec3, Vec3] | null {
  if (!vec.show_trail || !vec.terms || vec.terms.length === 0) return null;
  const primaryId = vec.terms[0].param_id;
  const param = (params ?? []).find((p) => p.id === primaryId);
  if (!param) return null;

  const atMin: Record<string, number> = { ...paramValues, [primaryId]: param.min };
  const atMax: Record<string, number> = { ...paramValues, [primaryId]: param.max };
  const originMin = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, atMin);
  const originMax = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, atMax);
  const tipMin = addVec3(originMin, evaluateVec3(vec.base, vec.terms, atMin));
  const tipMax = addVec3(originMax, evaluateVec3(vec.base, vec.terms, atMax));
  return [tipMin, tipMax];
}

/**
 * Estimates a clean bounding radius covering vectors, trails, points, and planes.
 */
export function computeSceneRadius(
  body: VectorSpace3dBody,
  paramValues: Readonly<Record<string, number>>,
): number {
  let maxR = 1.5;
  const consider = (p: Vec3) => {
    const r = normVec3(p);
    if (Number.isFinite(r) && r > maxR) maxR = r;
  };
  for (const vec of body.vectors) {
    const orig = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, paramValues);
    const dir = evaluateVec3(vec.base, vec.terms, paramValues);
    consider(orig);
    consider(addVec3(orig, dir));
    const trail = sampleVectorTrail(vec, body.params, paramValues);
    if (trail) {
      consider(trail[0]);
      consider(trail[1]);
    }
  }
  for (const pt of body.points ?? []) {
    consider(evaluateVec3(pt.position, pt.terms, paramValues));
  }
  for (const pl of body.planes ?? []) {
    const ext = pl.extent ?? 3.0;
    const ptR = normVec3(pl.point ?? [0, 0, 0]) + ext * 0.75;
    if (ptR > maxR) maxR = ptR;
  }
  return Math.min(Math.max(maxR, 2.0), 25.0);
}

/** Formats scalar readouts cleanly without `-0` or floating noise like `1.0000000001`. */
export function formatReadoutNumber(value: number): string {
  if (!Number.isFinite(value)) return "—";
  const snapped = Math.abs(value) < 1e-9 ? 0 : value;
  const rounded = Math.round(snapped * 10000) / 10000;
  return Object.is(rounded, -0) ? "0" : String(rounded);
}
