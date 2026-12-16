//! Declarative Math Scene IR, epistemic/structural validator, and immutable
//! scene store (Proposal 1 Slice 2a).
//!
//! Pure domain crate: zero UI, zero SQLite, zero executable code fields.

mod error;
mod ir;
pub mod sketch;
mod store;
mod validate;

pub use error::SceneError;
pub use ir::{
    CameraPreset3d, CompositeLayout, CompositePanel, CompositeSceneBody, DEFAULT_SCENES_REL_DIR,
    HighlightTarget, HighlightTone, MATH_SCENE_ARTIFACT_SCHEMA, MATH_SCENE_ID_PREFIX,
    MATH_SCENE_IR_VERSION, MathSceneSpec, MatrixCell, MatrixHighlight, MatrixRole, MatrixStep,
    MatrixStepperBody, NamedMatrix, ParameterStop, SageReceiptProvenance, ScalarParamTerm,
    SceneBody, SceneDiagnostic, SceneDiagnosticSeverity, SceneEpistemicStatus, SceneParameter,
    ScenePrediction, SpacePlane3d, SpacePoint3d, SpaceVector3d, StepCallout, StoredMathScene,
    VectorParamTerm, VectorReadout3d, VectorSpace3dBody,
};
pub use sketch::{
    ALLOWED_SKETCH_LIBS, DEFAULT_SKETCHES_REL_DIR, LARGE_SKETCH_WARN_BYTES, MAX_SKETCH_CAVEATS,
    MAX_SKETCH_HTML_BYTES, MAX_SKETCH_ILLUSTRATES, MAX_SKETCH_LIBS, MAX_SKETCH_SUMMARY_CHARS,
    MAX_SKETCH_TITLE_CHARS, MathSketchStore, SKETCH_ARTIFACT_SCHEMA, SKETCH_ID_PREFIX,
    SketchEpistemicStatus, SketchSpec, SketchValidationOutcome, StoredMathSketch,
    compute_sketch_id, parse_and_validate_sketch, validate_sketch,
};
pub use store::{MathSceneStore, compute_scene_id};
pub use validate::{
    DENSE_HIGHLIGHTS_WARN, MAX_3D_PARAMS, MAX_3D_PLANES, MAX_3D_POINTS, MAX_3D_READOUTS,
    MAX_3D_STOPS_PER_PARAM, MAX_3D_VECTORS, MAX_ASSUMPTIONS, MAX_CALLOUTS_PER_STEP, MAX_CAVEATS,
    MAX_CELL_LATEX_CHARS, MAX_COMPOSITE_PANELS, MAX_HIGHLIGHTS_PER_STEP, MAX_ILLUSTRATES,
    MAX_MATRICES, MAX_MATRIX_DIM, MAX_PREDICT_CHOICES, MAX_SCENE_JSON_BYTES, MAX_STEPS,
    MAX_SUBTITLE_CHARS, MAX_TITLE_CHARS, SceneValidationOutcome, WIDE_CELL_WARN_CHARS,
    parse_and_validate_scene, validate_scene,
};

#[cfg(test)]
mod tests {
    use mathscape_tool_sage::{
        SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageBackendKind, SageExactness,
        SageProbePurpose, SageProbeReceipt, SageProbeStatus, SageProfileSummary, SageReceiptStore,
        SageStructuredOutputs,
    };
    use serde_json::json;

    use super::*;

    fn wsp_matrix_stepper_json(receipt_ref: Option<&str>) -> serde_json::Value {
        let mut obj = json!({
            "ir_version": MATH_SCENE_IR_VERSION,
            "kind": "matrix_stepper",
            "title": "秩一投影算子 W'(α) = W - α v (v^T W) 逐列拆解",
            "subtitle": "Weight-Space Programming · 正交安全子空间零干扰演示",
            "illustrates": ["mathscape:semantic/rank1-projection"],
            "epistemic_status": "numeric_check",
            "assumptions_shown": ["v 为单位向量 (v^T v = 1)", "第二列 u 满足 v^T u = 0"],
            "caveats": ["本场景为 3×2 有理矩阵实例示意，非一般维数形式化证明。"],
            "matrices": [
                {
                    "id": "vT",
                    "label": "v^\\top",
                    "role": "input",
                    "rows": [[
                        { "latex": "\\frac{1}{3}", "value": 0.333333 },
                        { "latex": "\\frac{2}{3}", "value": 0.666667 },
                        { "latex": "\\frac{2}{3}", "value": 0.666667 }
                    ]]
                },
                {
                    "id": "W",
                    "label": "W",
                    "role": "input",
                    "col_labels": ["w_1", "u"],
                    "rows": [
                        [{ "latex": "1", "value": 1.0 }, { "latex": "2", "value": 2.0 }],
                        [{ "latex": "1", "value": 1.0 }, { "latex": "-1", "value": -1.0 }],
                        [{ "latex": "0", "value": 0.0 }, { "latex": "0", "value": 0.0 }]
                    ]
                },
                {
                    "id": "c",
                    "label": "c = v^\\top W",
                    "role": "intermediate",
                    "col_labels": ["c_1", "c_2"],
                    "rows": [[
                        { "latex": "1", "value": 1.0, "note": "v^T w_1 = 1/3 + 2/3 + 0 = 1" },
                        { "latex": "0", "value": 0.0, "note": "u ⊥ v ⇒ v^T u = 2/3 - 2/3 + 0 = 0" }
                    ]]
                }
            ],
            "steps": [
                {
                    "id": "dot_col1",
                    "title": "计算第 1 列在危险方向 v 上的投影系数 c₁",
                    "caption": "取 v^T 与 W 的第 1 列作内积，得到沿 v 方向的分量强度。",
                    "visible_matrices": ["vT", "W", "c"],
                    "operators": ["\\cdot", "="],
                    "highlights": [
                        { "matrix_id": "vT", "target": { "scope": "row", "index": 0 }, "tone": "primary", "label": "v^T" },
                        { "matrix_id": "W", "target": { "scope": "col", "index": 0 }, "tone": "secondary", "label": "w_1" },
                        { "matrix_id": "c", "target": { "scope": "cell", "row": 0, "col": 0 }, "tone": "result", "label": "c_1 = 1" }
                    ],
                    "formula_latex": "c_1 = v^\\top w_1 = \\frac{1}{3}\\cdot 1 + \\frac{2}{3}\\cdot 1 + \\frac{2}{3}\\cdot 0 = 1",
                    "callouts": [
                        { "label": "c_1", "latex": "1", "tone": "result" }
                    ],
                    "focus_matrix_id": "c"
                },
                {
                    "id": "dot_col2",
                    "title": "检验安全正交列 u 的零干扰",
                    "caption": "当 u 与 v 正交时，内积严格为 0，任意 α 都不会扰动该列。",
                    "predict": {
                        "prompt": "因为 u ⊥ v，无论把制动强度 α 调到 1、2 还是 6，第 2 列对应的更新量 α c₂ v 会是多少？",
                        "choices": ["恒为 0（零干扰）", "随 α 线性放大", "反号翻转"],
                        "reveal_note": "内积 c₂ = v^T u = 0 彻底锁死了外积项 α c₂ v = 0。"
                    },
                    "visible_matrices": ["vT", "W", "c"],
                    "operators": ["\\cdot", "="],
                    "highlights": [
                        { "matrix_id": "vT", "target": { "scope": "row", "index": 0 }, "tone": "primary" },
                        { "matrix_id": "W", "target": { "scope": "col", "index": 1 }, "tone": "secondary" },
                        { "matrix_id": "c", "target": { "scope": "cell", "row": 0, "col": 1 }, "tone": "result" }
                    ],
                    "formula_latex": "c_2 = v^\\top u = \\frac{1}{3}\\cdot 2 + \\frac{2}{3}(-1) + \\frac{2}{3}\\cdot 0 = 0"
                }
            ]
        });
        if let Some(r) = receipt_ref {
            obj["sage_receipt_ref"] = json!(r);
        }
        obj
    }

    #[test]
    fn validates_and_persists_wsp_matrix_stepper_with_sage_receipt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let receipt_store = SageReceiptStore::for_workspace(dir.path());
        let scene_store = MathSceneStore::for_workspace(dir.path());

        let profile = SageProfileSummary {
            id: "sage-10.10-local".to_owned(),
            backend_kind: SageBackendKind::SageMath,
            version: "SageMath version 10.10".to_owned(),
            fingerprint: "sha256:abc".to_owned(),
        };
        let code_sha = SageProbeReceipt::sha256_hex(b"assert_eq('ok', 1, 1)");
        let receipt_id = SageProbeReceipt::compute_receipt_id(
            &profile,
            SageProbePurpose::ComputeSceneData,
            SageProbeStatus::Ok,
            SageExactness::ExactSymbolic,
            &code_sha,
            &[],
            &SageStructuredOutputs::default(),
        );
        let receipt = SageProbeReceipt {
            schema_version: SAGE_RECEIPT_SCHEMA_VERSION.to_owned(),
            receipt_id: receipt_id.clone(),
            profile,
            purpose: SageProbePurpose::ComputeSceneData,
            target_refs: Vec::new(),
            inquiry_id: None,
            status: SageProbeStatus::Ok,
            epistemic_grade: SAGE_EPISTEMIC_GRADE.to_owned(),
            exactness: SageExactness::ExactSymbolic,
            assertions: Vec::new(),
            structured_outputs: SageStructuredOutputs::default(),
            diagnostics: Vec::new(),
            stdout_excerpt: String::new(),
            error_message: None,
            elapsed_ms: 28,
            code_sha256: code_sha,
            created_at: "2026-12-07T00:00:00Z".to_owned(),
        };
        receipt_store.save(&receipt).expect("save receipt");

        let outcome = parse_and_validate_scene(
            wsp_matrix_stepper_json(Some(&receipt_id)),
            Some(&receipt_store),
        );
        assert!(
            !outcome.has_errors(),
            "diagnostics={:?}",
            outcome.diagnostics
        );
        let prov = outcome
            .sage_receipt_provenance
            .clone()
            .expect("provenance resolved");
        assert_eq!(prov.receipt_id, receipt_id);
        assert_eq!(prov.exactness, SageExactness::ExactSymbolic);

        let stored = scene_store
            .store_validated(
                outcome.spec.expect("spec"),
                outcome.diagnostics,
                outcome.sage_receipt_provenance,
            )
            .expect("store scene");
        assert!(stored.scene_id.starts_with(MATH_SCENE_ID_PREFIX));
        let reloaded = scene_store.load(&stored.scene_id).expect("reload");
        assert_eq!(reloaded, stored);
    }

    #[test]
    fn rejects_epistemic_proof_claims_and_missing_caveats() {
        let mut proof_claim = wsp_matrix_stepper_json(None);
        proof_claim["epistemic_status"] = json!("proof");
        let res = parse_and_validate_scene(proof_claim, None);
        assert!(res.has_errors());
        assert_eq!(res.diagnostics[0].code, "epistemic_proof_claim_rejected");

        let mut no_caveats = wsp_matrix_stepper_json(None);
        no_caveats["caveats"] = json!([]);
        let res2 = parse_and_validate_scene(no_caveats, None);
        assert!(res2.has_errors());
        assert!(res2.diagnostics.iter().any(|d| d.code == "missing_caveats"));
    }

    #[test]
    fn rejects_out_of_bounds_highlights_and_unknown_matrix_refs() {
        let mut bad = wsp_matrix_stepper_json(None);
        bad["steps"][0]["highlights"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "matrix_id": "W",
                "target": { "scope": "col", "index": 9 },
                "tone": "warn"
            }));
        bad["steps"][0]["visible_matrices"]
            .as_array_mut()
            .unwrap()
            .push(json!("missing_M"));
        let res = parse_and_validate_scene(bad, None);
        assert!(res.has_errors());
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "highlight_out_of_bounds")
        );
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "unknown_matrix_ref")
        );
    }

    #[test]
    fn rejects_unsafe_markup_and_missing_sage_receipt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let receipt_store = SageReceiptStore::for_workspace(dir.path());
        let missing_ref = format!(
            "{}{}",
            mathscape_tool_sage::SAGE_RECEIPT_ID_PREFIX,
            "0".repeat(64)
        );
        let mut bad = wsp_matrix_stepper_json(Some(&missing_ref));
        bad["title"] = json!("<script>alert(1)</script>");
        let res = parse_and_validate_scene(bad, Some(&receipt_store));
        assert!(res.has_errors());
        assert!(res.diagnostics.iter().any(|d| d.code == "unsafe_markup"));
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "sage_receipt_not_found")
        );
    }

    #[test]
    fn validates_step_operators_and_warns_on_excess() {
        let mut bad = wsp_matrix_stepper_json(None);
        bad["steps"][0]["operators"] = json!(["\\cdot", "=", "+"]);
        let res = parse_and_validate_scene(bad, None);
        assert!(!res.has_errors(), "excess operators should only warn");
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "operator_count_mismatch")
        );

        let mut blank = wsp_matrix_stepper_json(None);
        blank["steps"][0]["operators"] = json!(["   "]);
        let res2 = parse_and_validate_scene(blank, None);
        assert!(res2.has_errors());
        assert!(res2.diagnostics.iter().any(|d| d.code == "empty_operator"));
    }

    #[test]
    fn validates_vector_space_3d_and_composite_exp1_golden_case() {
        let v3d = json!({
            "ir_version": MATH_SCENE_IR_VERSION,
            "kind": "vector_space_3d",
            "title": "广义投影 P_α = I - α v v^T 的三维几何轨线",
            "epistemic_status": "numeric_check",
            "assumptions_shown": ["v = (1/3, 2/3, 2/3)^T 为单位向量", "w_0 = (1, 1, 0)^T，v^T w_0 = 1"],
            "caveats": ["本场景仅展示 ℝ³ 中的具体向量算例，非高维一般性证明。"],
            "params": [{
                "id": "alpha",
                "label": "\\alpha",
                "min": 0.0,
                "max": 6.0,
                "step": 0.1,
                "default": 1.0,
                "stops": [
                    { "value": 0.0, "label": "原向量 w_0" },
                    { "value": 1.0, "label": "正交投影" },
                    { "value": 2.0, "label": "镜面反射" },
                    { "value": 6.0, "label": "强负反馈制动" }
                ]
            }],
            "planes": [{
                "id": "safe_plane",
                "label": "v^\\perp",
                "normal": [0.3333333, 0.6666667, 0.6666667],
                "extent": 3.0,
                "tone": "secondary"
            }],
            "vectors": [
                {
                    "id": "v",
                    "label": "v",
                    "base": [0.3333333, 0.6666667, 0.6666667],
                    "tone": "warn"
                },
                {
                    "id": "u",
                    "label": "u \\in v^\\perp",
                    "base": [2.0, -1.0, 0.0],
                    "tone": "secondary",
                    "note": "正交安全向量：任意 α 下零干扰"
                },
                {
                    "id": "w0",
                    "label": "w_0",
                    "base": [1.0, 1.0, 0.0],
                    "tone": "mute",
                    "dashed": true
                },
                {
                    "id": "w_alpha",
                    "label": "w'(\\alpha)",
                    "base": [1.0, 1.0, 0.0],
                    "terms": [{ "param_id": "alpha", "delta": [-0.3333333, -0.6666667, -0.6666667] }],
                    "tone": "result",
                    "show_trail": true
                }
            ],
            "readouts": [{
                "label": "v^\\top w'(\\alpha)",
                "base": 1.0,
                "terms": [{ "param_id": "alpha", "coeff": -1.0 }],
                "tone": "result"
            }]
        });
        let ok = parse_and_validate_scene(v3d.clone(), None);
        assert!(!ok.has_errors(), "diagnostics={:?}", ok.diagnostics);

        // Composite combining matrix_stepper + vector_space_3d (Golden Case 3)
        let matrix_src = wsp_matrix_stepper_json(None);
        let composite = json!({
            "ir_version": MATH_SCENE_IR_VERSION,
            "kind": "composite",
            "title": "Weight-Space Programming · 秩一投影双视角实验台",
            "epistemic_status": "numeric_check",
            "assumptions_shown": ["v^T v = 1", "u ⊥ v"],
            "caveats": ["3D 与 3×2 有理实例联动示意，非一般形式证明。"],
            "layout": "split_horizontal",
            "panels": [
                {
                    "id": "left_matrix",
                    "title": "代数拆解：W'(α) = W - α v (v^T W)",
                    "kind": "matrix_stepper",
                    "matrices": matrix_src["matrices"],
                    "steps": matrix_src["steps"]
                },
                {
                    "id": "right_3d",
                    "title": "几何轨线：拖动 α 观察穿过安全超平面 v^⊥",
                    "kind": "vector_space_3d",
                    "params": v3d["params"],
                    "planes": v3d["planes"],
                    "vectors": v3d["vectors"],
                    "readouts": v3d["readouts"]
                }
            ]
        });
        let comp_res = parse_and_validate_scene(composite, None);
        assert!(
            !comp_res.has_errors(),
            "diagnostics={:?}",
            comp_res.diagnostics
        );
    }

    #[test]
    fn rejects_invalid_3d_plane_normal_unknown_param_and_nested_composite() {
        let bad_3d = json!({
            "ir_version": MATH_SCENE_IR_VERSION,
            "kind": "vector_space_3d",
            "title": "bad 3d",
            "epistemic_status": "illustration",
            "caveats": ["demo"],
            "planes": [{ "id": "p", "label": "P", "normal": [0.0, 0.0, 0.0] }],
            "vectors": [{
                "id": "v",
                "label": "v",
                "base": [1.0, 0.0, 0.0],
                "terms": [{ "param_id": "missing_param", "delta": [1.0, 0.0, 0.0] }]
            }]
        });
        let res = parse_and_validate_scene(bad_3d, None);
        assert!(res.has_errors());
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "degenerate_plane_normal")
        );
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "unknown_param_ref")
        );

        let nested = json!({
            "ir_version": MATH_SCENE_IR_VERSION,
            "kind": "composite",
            "title": "nested",
            "epistemic_status": "illustration",
            "caveats": ["demo"],
            "panels": [
                { "id": "p1", "kind": "composite", "panels": [] },
                { "id": "p2", "kind": "vector_space_3d", "vectors": [{ "id": "v", "label": "v", "base": [1,0,0] }] }
            ]
        });
        let res2 = parse_and_validate_scene(nested, None);
        assert!(res2.has_errors());
        assert!(
            res2.diagnostics
                .iter()
                .any(|d| d.code == "nested_composite_disallowed")
        );
    }
}
