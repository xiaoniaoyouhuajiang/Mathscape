use mathscape_artifact::ArtifactPool;
use mathscape_mcp::{McpServer, McpWorkspace, tools};
use mathscape_scene::{SKETCH_ARTIFACT_SCHEMA, SKETCH_ID_PREFIX};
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

fn sample_sketch() -> Value {
    json!({
        "title": "Astra MLP 二分图 ↔ W_down 矩阵列 ↔ 残差流写入",
        "summary": "切换激活的 MLP 神经元或拖动标量 a_j，观察二分图红线束、W_down 第 j 列与残差流叠加项的同步高亮。",
        "html": r#"<div class="ms-grid-2">
  <div class="ms-card">
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 220 120" width="100%">
      <circle id="n0" cx="36" cy="40" r="11" fill="var(--ms-accent)" />
      <line x1="47" y1="40" x2="176" y2="30" stroke="var(--ms-star-gold)" stroke-width="2" />
    </svg>
    <div data-tex="h_{16} = \sum_j a_j w_j"></div>
  </div>
  <div class="ms-card">
    <label class="ms-control">
      <span>激活标量 a_j</span>
      <input id="aj" class="ms-slider" type="range" min="-2" max="2" step="0.1" value="1" />
    </label>
    <div id="out" class="ms-readout">a_j = 1.0</div>
  </div>
</div>
<script>
const aj = document.getElementById("aj");
const out = document.getElementById("out");
aj.addEventListener("input", () => {
  out.textContent = "a_j = " + Number(aj.value).toFixed(1);
});
</script>"#,
        "caveats": ["本图解为 3 维微型结构示意，仅用于建立空间同构直觉，非真实权重实测或形式证明。"],
        "illustrates": ["mathscape:semantic/mlp-down-proj"],
        "inquiry_id": "mathscape:inquiry/astra-001"
    })
}

#[test]
fn tools_list_exposes_sketch_propose_and_sketch_get() {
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
    for name in [tools::SKETCH_PROPOSE, tools::SKETCH_GET] {
        let def = tools
            .iter()
            .find(|item| item["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("{name} missing from tools/list"));
        assert_eq!(def["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(def["annotations"]["destructiveHint"], json!(false));
        assert_eq!(def["annotations"]["openWorldHint"], json!(false));
    }
}

#[test]
fn sketch_propose_validates_rejects_unsafe_and_persists_roundtrip() {
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws);

    // 1. Epistemic rejection (`epistemic_status != "illustration"`).
    let mut bad_epistemic = sample_sketch();
    bad_epistemic["epistemic_status"] = json!("proof");
    let rejected = call_tool(&server, tools::SKETCH_PROPOSE, bad_epistemic);
    assert_eq!(rejected["result"]["isError"], json!(false));
    assert_eq!(
        rejected["result"]["structuredContent"]["status"],
        json!("rejected")
    );
    assert_eq!(
        rejected["result"]["structuredContent"]["diagnostics"][0]["code"],
        json!("sketch_epistemic_status_must_be_illustration")
    );

    // 2. Security rejection (external network call).
    let mut unsafe_sketch = sample_sketch();
    unsafe_sketch["html"] = json!("<div>x</div><script>fetch('https://evil.test')</script>");
    let blocked = call_tool(&server, tools::SKETCH_PROPOSE, unsafe_sketch);
    assert_eq!(blocked["result"]["isError"], json!(false));
    assert_eq!(
        blocked["result"]["structuredContent"]["status"],
        json!("rejected")
    );
    let diag_codes: Vec<&str> = blocked["result"]["structuredContent"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(diag_codes.contains(&"sketch_network_api_forbidden"));
    assert!(diag_codes.contains(&"sketch_external_url_forbidden"));

    // 3. Valid sketch persists immutably under `.mathscape/sketch/<sha256>.json`.
    let ok = call_tool(&server, tools::SKETCH_PROPOSE, sample_sketch());
    assert_eq!(ok["result"]["isError"], json!(false));
    let sc = &ok["result"]["structuredContent"];
    assert_eq!(sc["status"], json!("ok"));
    let sketch_id = sc["sketch_id"].as_str().expect("sketch_id");
    assert!(sketch_id.starts_with(SKETCH_ID_PREFIX));
    assert_eq!(
        sc["sketch"]["schema_version"],
        json!(SKETCH_ARTIFACT_SCHEMA)
    );
    assert_eq!(
        sc["sketch"]["spec"]["epistemic_status"],
        json!("illustration")
    );
    assert_eq!(sc["sketch"]["spec"]["libs"], json!(["katex"]));

    // 4. `sketch.get` reads back identically.
    let fetched = call_tool(
        &server,
        tools::SKETCH_GET,
        json!({ "sketch_id": sketch_id }),
    );
    assert_eq!(fetched["result"]["isError"], json!(false));
    assert_eq!(
        fetched["result"]["structuredContent"]["status"],
        json!("ok")
    );
    assert_eq!(
        fetched["result"]["structuredContent"]["sketch"],
        sc["sketch"]
    );

    // 5. Missing valid-format sketch_id returns `not_found`.
    let missing_id = format!("{SKETCH_ID_PREFIX}{}", "0".repeat(64));
    let missing = call_tool(
        &server,
        tools::SKETCH_GET,
        json!({ "sketch_id": missing_id }),
    );
    assert_eq!(missing["result"]["isError"], json!(false));
    assert_eq!(
        missing["result"]["structuredContent"]["status"],
        json!("not_found")
    );
}
