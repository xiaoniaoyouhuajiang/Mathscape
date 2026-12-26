use mathscape_artifact::ArtifactPool;
use mathscape_mcp::{McpServer, McpWorkspace, tools};
use mathscape_store_sqlite::{InquiryMode, NewInquiry, SqliteArtifactStore};
use serde_json::{Value, json};

fn call_tool(server: &McpServer, name: &str, arguments: Value) -> (Value, bool) {
    let response = server
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .unwrap();
    (
        response["result"]["structuredContent"].clone(),
        response["result"]["isError"].as_bool().unwrap_or(true),
    )
}

#[test]
fn claim_upsert_requires_round_persists_drafts_and_never_touches_map() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    drop(ArtifactPool::create(&root).unwrap());
    let mut store = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
    let inq_id = "mathscape:inquiry/c1-mcp";
    store
        .create_inquiry(
            inq_id,
            &NewInquiry {
                text: "形式幂级数和实函数求值何时等价？".into(),
                refined_text: None,
                mode: InquiryMode::Perspective,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "2026-12-21T00:00:00Z",
        )
        .unwrap();
    drop(store);

    // 1. Initialize advertises R14 claim.upsert in MCP server instructions so
    // deferred-tool harnesses surface it in the mathscape namespace summary.
    let no_round = McpServer::new(McpWorkspace::open(&root).unwrap());
    let init = no_round
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        }))
        .unwrap();
    let instructions = init["result"]["instructions"].as_str().unwrap_or("");
    assert!(
        instructions.contains("R14") && instructions.contains("claim.upsert"),
        "initialize instructions must advertise R14 claim.upsert: {instructions}"
    );

    // 2. Without a bound round, claim.upsert is rejected.
    let (err_val, is_err) = call_tool(
        &no_round,
        tools::CLAIM_UPSERT,
        json!({
            "inquiry_id": inq_id,
            "status": "sketching",
            "user_claim": "两边都能代值"
        }),
    );
    assert!(is_err, "expected error without round: {err_val}");

    // 2. With a bound round, creating a probing claim succeeds and stays off the formal map.
    let server = McpServer::new(
        McpWorkspace::open(&root)
            .unwrap()
            .with_round(Some("round-c1".into()))
            .with_investigation(Some("sandbox:c1".into())),
    );
    let (res, is_err) = call_tool(
        &server,
        tools::CLAIM_UPSERT,
        json!({
            "inquiry_id": inq_id,
            "status": "probing",
            "user_claim": "1+2x+4x^2+... 与 1/(1-2x) 可以直接代任意实数",
            "agent_mirror": "我读到你画了一根双向箭头，认为两边在任意实数上值相等。",
            "active_probe": "如果取 x=1，左边部分和是 1+2+4+…，右边是 -1——你要给箭头补什么条件？",
            "probe_evidence_ref": "mathscape:sage-receipt/test-x1",
            "ink_ref": {
                "snapshot_id": "mathscape:ink-snapshot/page0",
                "page_index": 0,
                "label": "草图 1"
            },
            "summary": "记录首次反例追问"
        }),
    );
    assert!(!is_err, "unexpected error: {res}");
    assert_eq!(res["status"], "ok");
    assert_eq!(res["note"], "draft_only_not_on_map");
    let claim_id = res["claim"]["claim_id"].as_str().unwrap().to_owned();
    assert_eq!(res["claim"]["status"], "probing");
    assert_eq!(res["claim"]["is_active"], true);

    // 3. Agent cannot set status to archived or promoted.
    for forbidden in ["archived", "promoted"] {
        let (_, bad) = call_tool(
            &server,
            tools::CLAIM_UPSERT,
            json!({
                "inquiry_id": inq_id,
                "claim_id": claim_id,
                "status": forbidden
            }),
        );
        assert!(bad, "agent must not set status={forbidden}");
    }

    // 4. Updating to converged clears active_probe, preserves ink_ref, and leaves map empty.
    let (conv, is_err) = call_tool(
        &server,
        tools::CLAIM_UPSERT,
        json!({
            "inquiry_id": inq_id,
            "claim_id": claim_id,
            "status": "converged",
            "user_claim": "形式幂级数环里只对系数无条件成立；实数求值限定 |x| < 1/2。",
            "agent_mirror": "双方确认：形式系数恒等无条件成立，实数求值需要 |x| < 1/2。",
            "gap_note": "|x|<1/2 的绝对收敛证明暂记为欠账"
        }),
    );
    assert!(!is_err, "{conv}");
    assert_eq!(conv["claim"]["status"], "converged");
    assert!(conv["claim"]["active_probe"].is_null());
    assert_eq!(
        conv["claim"]["ink_ref"]["snapshot_id"],
        "mathscape:ink-snapshot/page0"
    );

    let store = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
    assert!(store.map_edit_snapshot().unwrap().objects.is_empty());
    assert_eq!(store.list_working_claims(inq_id).unwrap().len(), 1);
}

#[test]
fn c2_propose_origin_draft_id_validation_and_review_record_verdict_tool() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws-c2");
    drop(ArtifactPool::create(&root).unwrap());
    let mut store = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
    let inq_id = "mathscape:inquiry/c2-mcp";
    store
        .create_inquiry(
            inq_id,
            &NewInquiry {
                text: "正交投影与最佳逼近条件".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "2026-12-26T00:00:00Z",
        )
        .unwrap();
    drop(store);

    let server = McpServer::new(
        McpWorkspace::open(&root)
            .unwrap()
            .with_round(Some("round-c2".into()))
            .with_investigation(Some("sandbox:c2".into())),
    );

    // 0. Initialize advertises R15 review.record_verdict and C2 origin_draft_id.
    let init = server
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        }))
        .unwrap();
    let instructions = init["result"]["instructions"].as_str().unwrap_or("");
    assert!(
        instructions.contains("R15")
            && instructions.contains("review.record_verdict")
            && instructions.contains("origin_draft_id"),
        "initialize instructions must advertise C2 R15 & origin_draft_id: {instructions}"
    );

    // 1. Create a converged working claim.
    let (created, is_err) = call_tool(
        &server,
        tools::CLAIM_UPSERT,
        json!({
            "inquiry_id": inq_id,
            "status": "converged",
            "user_claim": "有限维子空间 U 上每一点存在唯一正交投影 p*",
            "agent_mirror": "双方确认：有限维欧氏空间中存在唯一正交分解与最佳逼近"
        }),
    );
    assert!(!is_err, "{created}");
    let claim_id = created["claim"]["claim_id"].as_str().unwrap().to_owned();

    // 2. Unknown `origin_draft_id` blocks `propose_changes` with `unknown_working_claim`.
    let (blocked_unknown, is_err) = call_tool(
        &server,
        tools::PROPOSE_CHANGES,
        json!({
            "request_id": "req-unknown-draft",
            "rationale": "bad draft ref",
            "serves": [inq_id],
            "origin_draft_id": "mathscape:working-claim/does-not-exist",
            "proposed_objects": [{
                "local_ref": "c1",
                "kind": "semantic_entity",
                "op": "create",
                "payload": {
                    "semantic_kind": "concept",
                    "preferred_labels": [{ "lang": "zh", "label": "正交投影" }]
                }
            }]
        }),
    );
    assert!(!is_err);
    assert_eq!(blocked_unknown["status"], "blocked");
    assert!(
        blocked_unknown["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "unknown_working_claim"),
        "{blocked_unknown}"
    );

    // 3. Valid `origin_draft_id` + matching `serves` stages cleanly and echoes `origin_draft_id`.
    let (staged, is_err) = call_tool(
        &server,
        tools::PROPOSE_CHANGES,
        json!({
            "request_id": "req-good-draft",
            "rationale": "编译收敛共识为正交投影概念",
            "serves": [inq_id],
            "origin_draft_id": claim_id,
            "proposed_objects": [
                {
                    "local_ref": "t1",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [{ "lang": "zh", "label": "内积空间" }]
                    }
                },
                {
                    "local_ref": "c1",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "concept",
                        "home_theory": "$new:t1",
                        "preferred_labels": [{ "lang": "zh", "label": "正交投影" }]
                    }
                }
            ]
        }),
    );
    assert!(!is_err, "{staged}");
    assert_eq!(staged["status"], "staged", "{staged}");
    assert_eq!(staged["origin_draft_id"], claim_id);

    // 4. `review.record_verdict` without a bound round is rejected.
    let no_round = McpServer::new(McpWorkspace::open(&root).unwrap());
    let (_, err_no_round) = call_tool(
        &no_round,
        tools::REVIEW_RECORD_VERDICT,
        json!({
            "object_id": "mathscape:semantic-entity/missing",
            "expected_revision": "sha256:0000",
            "verdict": "confirmed"
        }),
    );
    assert!(err_no_round);

    // 5. `review.record_verdict` with unknown object or missing counterexample_summary is rejected cleanly.
    let (_, err_missing_obj) = call_tool(
        &server,
        tools::REVIEW_RECORD_VERDICT,
        json!({
            "object_id": "mathscape:semantic-entity/missing",
            "expected_revision": "sha256:0000",
            "verdict": "counterexample_warning",
            "counterexample_summary": "x=1"
        }),
    );
    assert!(err_missing_obj);
}
