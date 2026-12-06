use mathscape_artifact::ArtifactPool;
use mathscape_mcp::{McpServer, McpWorkspace, tools};
use mathscape_tool_sage::{SageBackendKind, SageLaunchSpec, SageProfile, discover_profile};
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

#[test]
fn tools_list_includes_sage_docs_and_sage_probe_as_read_only() {
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws);
    let resp = server
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
        }))
        .expect("tools/list response");
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    for tool_name in [tools::SAGE_DOCS, tools::SAGE_PROBE] {
        let def = tools
            .iter()
            .find(|t| t["name"].as_str() == Some(tool_name))
            .unwrap_or_else(|| panic!("{tool_name} missing from tools/list"));
        assert_eq!(def["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(def["annotations"]["destructiveHint"], json!(false));
        assert_eq!(def["annotations"]["openWorldHint"], json!(false));
    }
}

#[test]
fn sage_docs_and_probe_validate_arguments() {
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws);

    // Missing both query and symbol => invalid_arg
    let resp = call_tool(&server, tools::SAGE_DOCS, json!({}));
    assert_eq!(resp["result"]["isError"], json!(true));
    assert_eq!(
        resp["result"]["structuredContent"]["error"]["code"],
        json!("invalid_arg")
    );

    // Invalid timeout_ms => invalid_arg
    let resp = call_tool(
        &server,
        tools::SAGE_PROBE,
        json!({
            "purpose": "verify_identity",
            "code": "assert_eq('ok', 1, 1)",
            "timeout_ms": 10,
        }),
    );
    assert_eq!(resp["result"]["isError"], json!(true));
    assert_eq!(
        resp["result"]["structuredContent"]["error"]["code"],
        json!("invalid_arg")
    );
}

#[test]
fn sage_probe_rejects_preparser_syntax_and_persists_receipt() {
    let (_dir, ws) = open_temp_workspace();
    let fake_profile = SageProfile::custom_unchecked(
        "fake-sage-lint-test",
        SageBackendKind::SageMath,
        "SageMath mock 10.10",
        SageLaunchSpec::python_binary("/nonexistent-python-not-spawned-for-lint"),
    );
    let server = McpServer::new(ws.with_sage_profile(fake_profile));

    let resp = call_tool(
        &server,
        tools::SAGE_PROBE,
        json!({
            "purpose": "verify_identity",
            "code": "R.<x> = QQ[]\np = x^2 + 1\n",
        }),
    );
    assert_eq!(resp["result"]["isError"], json!(false));
    let body = &resp["result"]["structuredContent"];
    assert_eq!(body["status"], json!("ok"));
    assert_eq!(body["receipt"]["status"], json!("lint_rejected"));
    assert_eq!(
        body["receipt"]["schema_version"],
        json!("sage_probe_receipt v0")
    );
    assert_eq!(
        body["receipt"]["epistemic_grade"],
        json!("computational_probe")
    );
    let receipt_id = body["receipt"]["receipt_id"].as_str().expect("receipt_id");
    assert!(receipt_id.starts_with("mathscape:sage-receipt/"));
}

#[test]
fn sage_mcp_live_docs_and_probe_roundtrip() {
    let profile = match discover_profile(None, None) {
        Ok(p) => p,
        Err(_) => {
            eprintln!("skipping live MCP Sage roundtrip (no local SageMath/SymPy found)");
            return;
        }
    };
    let (_dir, ws) = open_temp_workspace();
    let server = McpServer::new(ws.with_sage_profile(profile));

    let docs_resp = call_tool(
        &server,
        tools::SAGE_DOCS,
        json!({
            "symbol": "Matrix",
            "limit": 3,
        }),
    );
    assert_eq!(docs_resp["result"]["isError"], json!(false));
    assert_eq!(
        docs_resp["result"]["structuredContent"]["status"],
        json!("ok")
    );
    assert!(
        !docs_resp["result"]["structuredContent"]["entries"]
            .as_array()
            .expect("entries")
            .is_empty()
    );

    let probe_resp = call_tool(
        &server,
        tools::SAGE_PROBE,
        json!({
            "purpose": "verify_identity",
            "target_refs": ["mathscape:test/mcp-smoke"],
            "code": "assert_eq('sum', 2 + 3, 5, latex=r'2 + 3 = 5')\nemit_latex('val', 5)\n",
        }),
    );
    assert_eq!(probe_resp["result"]["isError"], json!(false));
    let sc = &probe_resp["result"]["structuredContent"];
    assert_eq!(sc["status"], json!("ok"));
    assert_eq!(sc["receipt"]["status"], json!("ok"));
    assert_eq!(sc["receipt"]["exactness"], json!("exact_symbolic"));
    assert_eq!(sc["receipt"]["assertions"][0]["passed"], json!(true));
    assert_eq!(
        sc["receipt"]["structured_outputs"]["latex_blocks"]["val"],
        json!("5")
    );
}
