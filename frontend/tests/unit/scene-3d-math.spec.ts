import { describe, expect, it } from "vitest";

import {
  computeSceneRadius,
  defaultParamValues,
  evaluateScalar,
  evaluateVec3,
  formatReadoutNumber,
  planeBasis3d,
  sampleVectorTrail,
  type VectorSpace3dBody,
} from "../../src/sandbox/scene-3d-math";

const EXP1_BODY: VectorSpace3dBody = {
  kind: "vector_space_3d",
  params: [
    {
      id: "alpha",
      label: "\\alpha",
      min: 0,
      max: 6,
      step: 0.1,
      default: 1,
      stops: [
        { value: 0, label: "原向量" },
        { value: 1, label: "正交投影" },
        { value: 2, label: "镜面反射" },
        { value: 6, label: "强负反馈制动" },
      ],
    },
  ],
  planes: [
    {
      id: "safe_plane",
      label: "v^\\perp",
      normal: [1 / 3, 2 / 3, 2 / 3],
      extent: 3,
    },
  ],
  vectors: [
    {
      id: "v",
      label: "v",
      base: [1 / 3, 2 / 3, 2 / 3],
      tone: "warn",
    },
    {
      id: "w_alpha",
      label: "w'(\\alpha)",
      base: [1, 1, 0],
      terms: [{ param_id: "alpha", delta: [-1 / 3, -2 / 3, -2 / 3] }],
      tone: "result",
      show_trail: true,
    },
  ],
  readouts: [
    {
      label: "v^\\top w'(\\alpha)",
      base: 1,
      terms: [{ param_id: "alpha", coeff: -1 }],
      tone: "result",
    },
  ],
};

describe("scene-3d-math pure affine evaluators", () => {
  it("evaluates Weight-Space Programming P_alpha(w0) across alpha = 0, 1, 2, 6", () => {
    const vec = EXP1_BODY.vectors[1];
    const ro = EXP1_BODY.readouts![0];

    expect(defaultParamValues(EXP1_BODY.params)).toEqual({ alpha: 1 });

    // alpha = 0 => w0 = (1, 1, 0), v^T w0 = 1
    expect(evaluateVec3(vec.base, vec.terms, { alpha: 0 })).toEqual([1, 1, 0]);
    expect(evaluateScalar(ro.base, ro.terms, { alpha: 0 })).toBeCloseTo(1, 9);

    // alpha = 1 => orthogonal projection onto v^perp: v^T w'(1) = 0
    const at1 = evaluateVec3(vec.base, vec.terms, { alpha: 1 });
    expect(at1[0]).toBeCloseTo(2 / 3, 9);
    expect(at1[1]).toBeCloseTo(1 / 3, 9);
    expect(at1[2]).toBeCloseTo(-2 / 3, 9);
    expect(evaluateScalar(ro.base, ro.terms, { alpha: 1 })).toBeCloseTo(0, 9);

    // alpha = 2 => mirror reflection across v^perp: v^T w'(2) = -1
    expect(evaluateScalar(ro.base, ro.terms, { alpha: 2 })).toBeCloseTo(-1, 9);

    // alpha = 6 => strong negative brake: v^T w'(6) = -5
    expect(evaluateScalar(ro.base, ro.terms, { alpha: 6 })).toBeCloseTo(-5, 9);
  });

  it("samples exact 1D trajectory trail and computes bounded scene radius", () => {
    const trail = sampleVectorTrail(EXP1_BODY.vectors[1], EXP1_BODY.params, { alpha: 1 });
    expect(trail).not.toBeNull();
    expect(trail![0]).toEqual([1, 1, 0]);
    expect(trail![1][0]).toBeCloseTo(-1, 9);
    expect(trail![1][1]).toBeCloseTo(-3, 9);
    expect(trail![1][2]).toBeCloseTo(-4, 9);

    const r = computeSceneRadius(EXP1_BODY, { alpha: 1 });
    expect(r).toBeGreaterThanOrEqual(5);
    expect(r).toBeLessThanOrEqual(25);
  });

  it("constructs an orthonormal tangent basis for any non-zero plane normal", () => {
    const { n, u, w } = planeBasis3d([1, 2, 2]);
    const dot = (a: [number, number, number], b: [number, number, number]) =>
      a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    expect(dot(n, n)).toBeCloseTo(1, 9);
    expect(dot(u, u)).toBeCloseTo(1, 9);
    expect(dot(w, w)).toBeCloseTo(1, 9);
    expect(dot(n, u)).toBeCloseTo(0, 9);
    expect(dot(n, w)).toBeCloseTo(0, 9);
    expect(dot(u, w)).toBeCloseTo(0, 9);
  });

  it("formats scalar readouts cleanly without negative zero or float tails", () => {
    expect(formatReadoutNumber(-1e-12)).toBe("0");
    expect(formatReadoutNumber(-0)).toBe("0");
    expect(formatReadoutNumber(1.00000001)).toBe("1");
    expect(formatReadoutNumber(-0.3333333)).toBe("-0.3333");
    expect(formatReadoutNumber(Number.NaN)).toBe("—");
  });
});
