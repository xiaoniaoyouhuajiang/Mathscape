use mathscape_artifact::ArtifactPool;
use mathscape_mcp::{McpServer, McpWorkspace, tools};
use mathscape_scene::{MATH_SCENE_ARTIFACT_SCHEMA, MATH_SCENE_ID_PREFIX, MATH_SCENE_IR_VERSION};
use mathscape_tool_sage::discover_profile;
use serde_json::{Value, json};

fn open_temp_workspace() -> (tempfile::TempDir, McpWorkspace) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    let pool = ArtifactPool::create(&root).expect("create artifact pool");
    drop(pool);
    let ws = McpWorkspace::open(&root).expect("open mcp workspace");
    (dir, ws)
}

fn call_tool(server: &McpServer, name: &str, arguments: Value) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments,
        }
    });
    server.handle_message(req).expect("JSON-RPC response")
}

fn sample_matrix_scene(receipt_ref: Option<&str>) -> Value {
    let mut scene = json!({
        "ir_version": MATH_SCENE_IR_VERSION,
        "kind": "matrix_stepper",
        "title": "广义投影算子 W'(α) = W - α v (v^T W) 步进拆解",
        "subtitle": "Weight-Space Programming · 秩一外积更新演示",
        "illustrates": ["mathscape:semantic/rank1-projection"],
        "epistemic_status": "numeric_check",
        "assumptions_shown": ["v^T v = 1", "第二列 u 满足 v^T u = 0"],
        "caveats": ["本场景仅展示 3×2 有理矩阵实例的算子分解，非形式化证明。"],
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
                    [{ "latex": "1" }, { "latex": "2" }],
                    [{ "latex": "1" }, { "latex": "-1" }],
                    [{ "latex": "0" }, { "latex": "0" }]
                ]
            },
            {
                "id": "c",
                "label": "c = v^\\top W",
                "role": "intermediate",
                "col_labels": ["c_1", "c_2"],
                "rows": [[
                    { "latex": "1", "note": "1/3 + 2/3 + 0 = 1" },
                    { "latex": "0", "note": "u ⊥ v ⇒ v^T u = 0" }
                ]]
            }
        ],
        "steps": [
            {
                "id": "step_dot",
                "title": "计算第二列正交向量 u 的投影内积",
                "caption": "行向量 v^T 与正交列 u 作内积，系数严格为零。",
                "predict": {
                    "prompt": "u 满足 v^T u = 0 时，改变 α 会影响 W'(α) 的第二列吗？",
                    "choices": ["不会改变（零干扰）", "会线性缩放"],
                    "reveal_note": "因为 c_2 = 0，外积列 α c_2 v 恒为零向量。"
                },
                "visible_matrices": ["vT", "W", "c"],
                "highlights": [
                    { "matrix_id": "vT", "target": { "scope": "row", "index": 0 }, "tone": "primary" },
                    { "matrix_id": "W", "target": { "scope": "col", "index": 1 }, "tone": "secondary" },
                    { "matrix_id": "c", "target": { "scope": "cell", "row": 0, "col": 1 }, "tone": "result" }
                ],
                "formula_latex": "c_2 = v^\\top u = \\frac{2}{3} - \\frac{2}{3} + 0 = 0",
                "callouts": [
                    { "label": "c_2", "latex": "0", "tone": "result" }
                ],
                "focus_matrix_id": "c"
            }
        ]
    });
    if let Some(r) = receipt_ref {
        scene["sage_receipt_ref"] = json!(r);
    }
    scene
}

#[test]
fn tools_list_exposes_scene_propose_and_scene_get() {
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws);
    let resp = server
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
        }))
        .expect("tools/list");
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    for name in [tools::SCENE_PROPOSE, tools::SCENE_GET] {
        let def = tools
            .iter()
            .find(|item| item["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("{name} missing from tools/list"));
        assert_eq!(def["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(def["annotations"]["destructiveHint"], json!(false));
    }
}

#[test]
fn scene_propose_validates_persists_and_scene_get_reads_back() {
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws);

    // 1. Epistemic rejection (`epistemic_status: "proof"`).
    let mut bad = sample_matrix_scene(None);
    bad["epistemic_status"] = json!("proof");
    let rejected = call_tool(&server, tools::SCENE_PROPOSE, json!({ "scene": bad }));
    assert_eq!(rejected["result"]["isError"], json!(false));
    assert_eq!(
        rejected["result"]["structuredContent"]["status"],
        json!("rejected")
    );
    assert_eq!(
        rejected["result"]["structuredContent"]["diagnostics"][0]["code"],
        json!("epistemic_proof_claim_rejected")
    );

    // 2. Valid scene persists with deterministic scene_id.
    let ok = call_tool(
        &server,
        tools::SCENE_PROPOSE,
        json!({ "scene": sample_matrix_scene(None) }),
    );
    assert_eq!(ok["result"]["isError"], json!(false));
    let sc = &ok["result"]["structuredContent"];
    assert_eq!(sc["status"], json!("ok"));
    let scene_id = sc["scene_id"].as_str().expect("scene_id");
    assert!(scene_id.starts_with(MATH_SCENE_ID_PREFIX));
    assert_eq!(
        sc["scene"]["schema_version"],
        json!(MATH_SCENE_ARTIFACT_SCHEMA)
    );

    // 3. `scene.get` reads it back unchanged.
    let fetched = call_tool(&server, tools::SCENE_GET, json!({ "scene_id": scene_id }));
    assert_eq!(fetched["result"]["isError"], json!(false));
    assert_eq!(
        fetched["result"]["structuredContent"]["status"],
        json!("ok")
    );
    assert_eq!(fetched["result"]["structuredContent"]["scene"], sc["scene"]);

    // 4. Unknown valid-format scene_id returns business `not_found`.
    let missing_id = format!("{MATH_SCENE_ID_PREFIX}{}", "0".repeat(64));
    let missing = call_tool(&server, tools::SCENE_GET, json!({ "scene_id": missing_id }));
    assert_eq!(missing["result"]["isError"], json!(false));
    assert_eq!(
        missing["result"]["structuredContent"]["status"],
        json!("not_found")
    );
}

#[test]
fn live_sage_probe_binds_to_scene_propose_provenance() {
    let profile = match discover_profile(None, None) {
        Ok(p) => p,
        Err(_) => {
            eprintln!("skipping live sage.probe -> scene.propose binding test");
            return;
        }
    };
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws.with_sage_profile(profile));

    let probe_resp = call_tool(
        &server,
        tools::SAGE_PROBE,
        json!({
            "purpose": "compute_scene_data",
            "code": "assert_eq('orth', 2 - 2, 0, latex=r'v^\\top u = 0')\n",
        }),
    );
    let receipt_id = probe_resp["result"]["structuredContent"]["receipt"]["receipt_id"]
        .as_str()
        .expect("receipt_id");

    let proposed = call_tool(
        &server,
        tools::SCENE_PROPOSE,
        json!({ "scene": sample_matrix_scene(Some(receipt_id)) }),
    );
    let sc = &proposed["result"]["structuredContent"];
    assert_eq!(sc["status"], json!("ok"), "sc={sc}");
    assert_eq!(
        sc["scene"]["sage_receipt_provenance"]["receipt_id"],
        json!(receipt_id)
    );
    assert_eq!(
        sc["scene"]["sage_receipt_provenance"]["exactness"],
        json!("exact_symbolic")
    );

    // Golden Case 3: composite scene combining matrix_stepper + vector_space_3d backed by the same receipt.
    let matrix_scene = sample_matrix_scene(None);
    let composite = json!({
        "ir_version": MATH_SCENE_IR_VERSION,
        "kind": "composite",
        "title": "实验 1 · 秩一投影算子代数与 3D 几何双视角",
        "epistemic_status": "numeric_check",
        "assumptions_shown": ["v = (1/3, 2/3, 2/3)^T", "u ⊥ v"],
        "caveats": ["3D 与 3×2 实例演示，非一般维数形式化证明。"],
        "sage_receipt_ref": receipt_id,
        "layout": "split_horizontal",
        "panels": [
            {
                "id": "algebra",
                "title": "矩阵列拆解",
                "kind": "matrix_stepper",
                "matrices": matrix_scene["matrices"],
                "steps": matrix_scene["steps"]
            },
            {
                "id": "geometry",
                "title": "3D 安全超平面投影",
                "kind": "vector_space_3d",
                "params": [{
                    "id": "alpha",
                    "label": "\\alpha",
                    "min": 0.0,
                    "max": 6.0,
                    "step": 0.1,
                    "default": 1.0,
                    "stops": [
                        { "value": 1.0, "label": "正交投影" },
                        { "value": 2.0, "label": "镜面反射" },
                        { "value": 6.0, "label": "强负反馈制动" }
                    ]
                }],
                "planes": [{
                    "id": "safe",
                    "label": "v^\\perp",
                    "normal": [0.3333333, 0.6666667, 0.6666667],
                    "extent": 3.0
                }],
                "vectors": [
                    { "id": "v", "label": "v", "base": [0.3333333, 0.6666667, 0.6666667], "tone": "warn" },
                    { "id": "w_alpha", "label": "w'(\\alpha)", "base": [1.0, 1.0, 0.0], "terms": [{ "param_id": "alpha", "delta": [-0.3333333, -0.6666667, -0.6666667] }], "tone": "result", "show_trail": true }
                ],
                "readouts": [{
                    "label": "v^\\top w'(\\alpha)",
                    "base": 1.0,
                    "terms": [{ "param_id": "alpha", "coeff": -1.0 }],
                    "tone": "result"
                }]
            }
        ]
    });
    let comp_resp = call_tool(&server, tools::SCENE_PROPOSE, json!({ "scene": composite }));
    assert_eq!(comp_resp["result"]["isError"], json!(false));
    assert_eq!(
        comp_resp["result"]["structuredContent"]["status"],
        json!("ok"),
        "comp_resp={comp_resp}"
    );
    let comp_id = comp_resp["result"]["structuredContent"]["scene_id"]
        .as_str()
        .expect("composite scene_id");
    let reloaded = call_tool(&server, tools::SCENE_GET, json!({ "scene_id": comp_id }));
    assert_eq!(
        reloaded["result"]["structuredContent"]["scene"]["spec"]["kind"],
        json!("composite")
    );
}
