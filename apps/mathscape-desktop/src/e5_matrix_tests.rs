//! E5 end-to-end verification matrix covering all 32 `EntityKind`s, the §4
//! $a_0 = 1, a_{n+1} = 2 a_n$ round-trip transport / method-promotion route,
//! the §5 $a x = b$ branching proof / certificate-separation route, and full
//! R3 / R4 / MCP / Desktop governance & restart readback
//! (`docs/proposals/emir-proposal-coverage-v0.1.md` §1, §3–§6.3).

use std::path::PathBuf;

use mathscape_artifact::{ArtifactMetadata, ArtifactPool};
use mathscape_domain::{ActorRef, MediaType, RightsRecord, RightsStatus};
use mathscape_mcp::{McpServer, McpWorkspace};
use mathscape_store_sqlite::{
    InquiryMode, NewInquiry, NewReceipt, ReceiptForm, ReceiptSource, SelfAssessment,
    SqliteArtifactStore,
};
use mathscape_tool_sage::{
    DEFAULT_RECEIPTS_REL_DIR, SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion,
    SageBackendKind, SageExactness, SageProbePurpose, SageProbeReceipt, SageProbeStatus,
    SageProfileSummary, SageReceiptStore, SageStructuredOutputs,
};
use serde_json::{Value, json};

use crate::DesktopService;
use crate::change_sets::{
    ChangeSetSelection, accept_batch, accept_items, amend_item, list_queue, plan_batch, plan_items,
    reject_items,
};
use crate::inquiries;
use crate::semantic;

const INV: &str = "sandbox:e5-matrix";
const MD: &str = concat!(
    "# 第一章 递推与母函数\n\n",
    "定义 1.1（几何递推数列）：设 $a_0 = 1$，$a_{n+1} = 2a_n$（$n \\ge 0$）。\n\n",
    "定理 1.2（形式幂级数通项）：在 $\\mathbb{Q}[[x]]$ 中 $(1-2x)A(x)=1$，故 $a_n = 2^n$。\n\n",
    "注 1.3（收敛边界）：仅当 $|x| < 1/2$ 时可作实数代值；$x=1$ 处级数发散，不能得出 $\\sum 2^n = -1$。\n\n",
    "例 1.4（线性方程分情况）：在实数域中解 $ax = b$，须区分 $a = 0$ 与 $a \\ne 0$。\n\n",
    "例 1.5（第二递推实例）：设 $b_0 = 1, b_{n+1} = 3b_n$，同样可用普通母函数求得 $b_n = 3^n$。\n"
);

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
    md: String,
}

fn fixture() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let metadata = ArtifactMetadata::new(
        None,
        MediaType::parse("text/markdown").unwrap(),
        Some("e5-notes.md".into()),
        None,
        RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
    );
    let md = pool
        .import_bytes(MD.as_bytes(), metadata, ActorRef::parse("test").unwrap())
        .unwrap()
        .stable_id()
        .to_string();
    drop(pool);
    Fx {
        _dir: dir,
        root,
        md,
    }
}

/// Calls an MCP tool on a **fresh** `McpWorkspace::open` (simulating restart/new process).
fn call_mcp(fx: &Fx, tool: &str, args: Value) -> (Value, bool) {
    let server = McpServer::new(
        McpWorkspace::open(&fx.root)
            .unwrap()
            .with_round(Some("round-e5".into()))
            .with_investigation(Some(INV.into())),
    );
    let response = server
        .handle_message(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": tool, "arguments": args }
        }))
        .unwrap();
    (
        response["result"]["structuredContent"].clone(),
        response["result"]["isError"].as_bool().unwrap_or(true),
    )
}

fn propose(fx: &Fx, body: Value) -> Value {
    let (res, is_error) = call_mcp(fx, "propose_changes", body);
    assert!(!is_error, "MCP tool error: {res}");
    res
}

fn graph_get(fx: &Fx, id: &str) -> Value {
    let (res, is_error) = call_mcp(
        fx,
        "graph.get",
        json!({ "node_id": id, "scope": "accepted" }),
    );
    assert!(!is_error, "graph.get failed for {id}: {res}");
    res
}

fn graph_neighborhood(fx: &Fx, seed_id: &str, preset: &str, depth: u32) -> Value {
    let (res, is_error) = call_mcp(
        fx,
        "graph.neighborhood",
        json!({
            "node_id": seed_id,
            "preset": preset,
            "depth": depth,
            "scope": "accepted"
        }),
    );
    assert!(
        !is_error,
        "graph.neighborhood({preset}) failed for {seed_id}: {res}"
    );
    res
}

fn workspace_search(fx: &Fx, query: &str, kinds: Value, semantic_kind: Option<&str>) -> Value {
    let mut args = json!({
        "query": query,
        "kinds": kinds,
        "scope": "accepted"
    });
    if let Some(sk) = semantic_kind {
        args["semantic_kind"] = json!(sk);
    }
    let (res, is_error) = call_mcp(fx, "workspace.search", args);
    assert!(!is_error, "workspace.search({query}) failed: {res}");
    res
}

fn span_item(fx: &Fx, local: &str, quote: &str) -> Value {
    let start = MD.find(quote).expect("quote in fixture MD");
    let end = start + quote.len();
    json!({
        "local_ref": local,
        "kind": "source_span",
        "op": "create",
        "payload": {
            "artifact_id": fx.md,
            "md_byte_range": { "start": start, "end": end },
            "granularity": "inline",
            "quote": quote
        }
    })
}

fn sel(res: &Value) -> ChangeSetSelection {
    ChangeSetSelection {
        change_set_id: res["change_set_id"].as_str().unwrap().to_owned(),
        version: res["version"].as_i64().unwrap(),
        proposal_fingerprint: res["proposal_fingerprint"].as_str().unwrap().to_owned(),
    }
}

fn staged_id(res: &Value, local: &str) -> String {
    res["staged_ids"][local]
        .as_str()
        .unwrap_or_else(|| panic!("missing staged_id for {local} in {res}"))
        .to_owned()
}

fn accept_all(fx: &Fx, res: &Value) {
    let selection = sel(res);
    let plan = plan_batch(&fx.root, INV, vec![selection.clone()]).unwrap();
    assert_eq!(
        format!("{:?}", plan.impact.status),
        "Ready",
        "plan not ready: {:?}",
        plan.impact.diagnostics
    );
    accept_batch(
        &fx.root,
        INV,
        plan.selections,
        plan.base_commit,
        plan.batch_plan_fingerprint,
    )
    .unwrap();
}

fn has_diag(res: &Value, level: &str, code: &str) -> bool {
    res["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|d| d["level"] == level && d["code"] == code)
}

fn save_sage_counterexample_receipt(fx: &Fx, code: &str) -> String {
    let store = SageReceiptStore::new(fx.root.join(DEFAULT_RECEIPTS_REL_DIR));
    let profile = SageProfileSummary {
        id: "sage-e5-test".into(),
        backend_kind: SageBackendKind::SageMath,
        version: "SageMath 10.5".into(),
        fingerprint: "sha256:e5".into(),
    };
    let assertions = vec![SageAssertion {
        name: "partial_sum_diverges_at_x1".into(),
        passed: false,
        latex: Some("2^{N+1}-1 \\to +\\infty".into()),
        detail: Some("at x = 1, partial sum for N=10 is 2047 != -1".into()),
    }];
    let code_sha256 = SageProbeReceipt::sha256_hex(code.as_bytes());
    let receipt_id = SageProbeReceipt::compute_receipt_id(
        &profile,
        SageProbePurpose::FindCounterexample,
        SageProbeStatus::AssertionFailed,
        SageExactness::ExactSymbolic,
        &code_sha256,
        &assertions,
        &SageStructuredOutputs::default(),
    );
    let receipt = SageProbeReceipt {
        schema_version: SAGE_RECEIPT_SCHEMA_VERSION.into(),
        receipt_id: receipt_id.clone(),
        profile,
        purpose: SageProbePurpose::FindCounterexample,
        target_refs: vec![],
        inquiry_id: None,
        status: SageProbeStatus::AssertionFailed,
        epistemic_grade: SAGE_EPISTEMIC_GRADE.into(),
        exactness: SageExactness::ExactSymbolic,
        assertions,
        structured_outputs: SageStructuredOutputs::default(),
        diagnostics: vec![],
        stdout_excerpt: "N=10 -> 2047 != -1".into(),
        error_message: None,
        elapsed_ms: 12,
        code_sha256,
        created_at: "2026-12-20T00:00:00Z".into(),
    };
    store.save(&receipt).unwrap();
    receipt_id
}

fn desktop_service(fx: &Fx) -> DesktopService {
    DesktopService::open(&fx.root).unwrap()
}

/// Verifies all 12 system-issued `EntityKind`s are explicitly blocked with
/// `forbidden_system_kind`, and checks `source_unit.local_references` isolation
/// (unresolved / candidate / ambiguous / broken references never project `cites`).
#[test]
fn e5_all_12_system_kinds_rejected_and_local_references_verified() {
    let fx = fixture();

    // 1. Every one of the 12 system-issued kinds must be rejected with `forbidden_system_kind`.
    let system_kinds = [
        "source_work",
        "source_edition",
        "source_artifact",
        "ingestion_request",
        "ingestion_result",
        "conversion_run",
        "document_index",
        "region_candidate",
        "map_build_unit",
        "boundary_issue",
        "parse_issue",
        "quality_report",
    ];
    for kind in system_kinds {
        let res = propose(
            &fx,
            json!({
                "request_id": format!("e5-sys-{kind}"),
                "rationale": format!("尝试伪造系统对象 {kind}"),
                "serves": "exploration",
                "proposed_objects": [{
                    "local_ref": "sys.bad",
                    "kind": kind,
                    "op": "create",
                    "payload": {}
                }]
            }),
        );
        assert_eq!(
            res["status"], "blocked",
            "expected blocked for {kind}: {res}"
        );
        assert!(
            has_diag(&res, "error", "forbidden_system_kind"),
            "missing forbidden_system_kind for {kind}: {res}"
        );
    }

    // 2. Source layer: `source_span` + `source_unit` with addressable `local_references`
    //    (both `resolved` and `unresolved`) + `source_relation`.
    let q1 = "定义 1.1（几何递推数列）：设 $a_0 = 1$，$a_{n+1} = 2a_n$（$n \\ge 0$）。";
    let q2 =
        "定理 1.2（形式幂级数通项）：在 $\\mathbb{Q}[[x]]$ 中 $(1-2x)A(x)=1$，故 $a_n = 2^n$。";
    let src_ok = propose(
        &fx,
        json!({
            "request_id": "e5-source-local-refs",
            "rationale": "验证来源单元 local_references（resolved 与 unresolved 边界）与来源关系",
            "serves": "exploration",
            "proposed_objects": [
                span_item(&fx, "sp.def", q1),
                span_item(&fx, "sp.thm", q2),
                {
                    "local_ref": "u.def",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "definition",
                        "display_title": "定义 1.1 几何递推数列",
                        "parent": null,
                        "source_spans": ["$new:sp.def"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "u.thm",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "statement",
                        "display_title": "定理 1.2 形式幂级数通项",
                        "parent": null,
                        "source_spans": ["$new:sp.thm"],
                        "completeness": "complete",
                        "local_references": [
                            {
                                "ref_id": "ref_def_1_1",
                                "surface_form": "定义 1.1",
                                "source_span": "$new:sp.thm",
                                "status": "resolved",
                                "candidate_targets": ["$new:u.def"],
                                "resolution_reason": "同章唯一匹配的几何递推定义"
                            },
                            {
                                "ref_id": "ref_ch4_missing",
                                "surface_form": "参看第 4 章注记",
                                "source_span": "$new:sp.thm",
                                "status": "unresolved",
                                "candidate_targets": [],
                                "resolution_reason": "第 4 章尚未导入工作区"
                            }
                        ]
                    }
                }
            ],
            "proposed_relations": [{
                "local_ref": "rel.cites",
                "kind": "source_relation",
                "op": "create",
                "relation": "cites",
                "source": "$new:u.thm",
                "target": "$new:u.def",
                "evidence_spans": ["$new:sp.thm"]
            }]
        }),
    );
    assert_eq!(src_ok["status"], "staged", "{src_ok}");
    accept_all(&fx, &src_ok);

    // Negative check: `unresolved` reference claiming a target must fail `inconsistent_local_reference`.
    let u_def_id = staged_id(&src_ok, "u.def");
    let u_thm_id = staged_id(&src_ok, "u.thm");
    let bad_ref = propose(
        &fx,
        json!({
            "request_id": "e5-bad-local-ref",
            "rationale": "非法 unresolved 却带目标",
            "serves": "exploration",
            "proposed_objects": [
                span_item(&fx, "sp.bad", q2),
                {
                    "local_ref": "u.bad",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "remark",
                        "display_title": "非法引用",
                        "parent": null,
                        "source_spans": ["$new:sp.bad"],
                        "completeness": "complete",
                        "local_references": [{
                            "ref_id": "bad_unresolved",
                            "surface_form": "定义 1.1",
                            "source_span": "$new:sp.bad",
                            "status": "unresolved",
                            "candidate_targets": [u_def_id],
                            "resolution_reason": "故意填错以触发一致性检查"
                        }]
                    }
                }
            ]
        }),
    );
    assert_eq!(bad_ref["status"], "blocked", "{bad_ref}");
    assert!(
        has_diag(&bad_ref, "error", "inconsistent_local_reference"),
        "{bad_ref}"
    );

    // Reopen & verify only the explicit `cites` edge exists (unresolved ref never projects `cites`).
    let nb = graph_neighborhood(&fx, &u_thm_id, "structural", 1);
    let cites_count = nb["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["relation"] == "cites")
        .count();
    assert_eq!(
        cites_count, 1,
        "unresolved local_reference must not project cites: {nb}"
    );
}

/// Full §4 ($a_0 = 1, a_{n+1} = 2a_n$) round-trip verification covering:
/// - E1 (`mathematical_object`, `proof` outline -> transition upgrade, `method_pattern`
///   single-instance candidate warning -> 2nd instance promotion)
/// - E3 (`DialectScope.parent_scope`, `local_symbols[].symbol_id`, `OperationalProfile`,
///   `TheoryAdapter`, `Evidence` backed by real `SageProbeReceipt` + E-H1 `broken_guards`,
///   `Alignment` with `LocalSymbolRef` + E-H1 `target_guards` + `evidence_refs`,
///   `RepresentationBinding` with E-H3 `symbol_id` + `theory_adapter` + `operational_profile`)
/// - E4 (`Transport` equivalence + goal_reduction, `Macro` with E-H2 `trigger_cues` + `reuse_sites`
///   + `extension_event`, `Inference` with `direction_semantics`, `Debt` with `failure_mode = transport`)
/// - R4 direct amendment (`user:amend`) + D17 partial reject of `t.fps_to_eval_x1` (cascading its
///   debt & counterexample while keeping `t.seq_to_fps` & formal derivation intact!)
/// - R3 object-level receipt & inquiry lens consistency
/// - Fresh-store restart readback (`graph.get`, `graph.neighborhood`, `workspace.search`,
///   `semantic::object_detail_with_scope`, `ownership`, `trust.proof == none`)
/// - Comprehensive negative tests across E1, E3, and E4.
#[test]
fn e5_pow2_roundtrip_transport_method_promotion_partial_reject_r3_r4_and_reopen() {
    let fx = fixture();
    let sage_receipt_id =
        save_sage_counterexample_receipt(&fx, "assert sum(2**n for n in range(11)) == -1");

    let inq = inquiries::create(
        &fx.root,
        &NewInquiry {
            text: "为什么 a_0=1, a_{n+1}=2a_n 的形式幂级数得出 a_n=2^n，却不能在 x=1 代值成 -1？"
                .into(),
            refined_text: None,
            mode: InquiryMode::Mastery,
            parent_id: None,
            anchors: vec![],
        },
    )
    .unwrap();

    let q_def = "定义 1.1（几何递推数列）：设 $a_0 = 1$，$a_{n+1} = 2a_n$（$n \\ge 0$）。";
    let q_thm =
        "定理 1.2（形式幂级数通项）：在 $\\mathbb{Q}[[x]]$ 中 $(1-2x)A(x)=1$，故 $a_n = 2^n$。";
    let q_note = "注 1.3（收敛边界）：仅当 $|x| < 1/2$ 时可作实数代值；$x=1$ 处级数发散，不能得出 $\\sum 2^n = -1$。";
    let q_ex2 = "例 1.5（第二递推实例）：设 $b_0 = 1, b_{n+1} = 3b_n$，同样可用普通母函数求得 $b_n = 3^n$。";

    // Stage 1: Foundation objects (source units, parent/child dialect scopes, E1 subclasses,
    // R_seq / R_fps / R_eval, operational_profile, theory_adapter, representation_binding, alignment).
    let base = propose(
        &fx,
        json!({
            "request_id": "e5-pow2-stage1-base",
            "rationale": "【正常建图】建立 a_n = 2^n 的基础语义实体、三表示核、继承方言、适配器与单实例候选方法模式",
            "target_object": "e.obj.pow2_seq",
            "serves": [inq.inquiry_id],
            "proposed_objects": [
                span_item(&fx, "sp.def", q_def),
                span_item(&fx, "sp.thm", q_thm),
                span_item(&fx, "sp.note", q_note),
                span_item(&fx, "sp.ex2", q_ex2),
                {
                    "local_ref": "u.def",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "definition",
                        "display_title": "定义 1.1 几何递推数列",
                        "parent": null,
                        "source_spans": ["$new:sp.def"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "u.thm",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "statement",
                        "display_title": "定理 1.2 形式幂级数通项",
                        "parent": null,
                        "source_spans": ["$new:sp.thm"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "u.note",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "remark",
                        "display_title": "注 1.3 收敛边界",
                        "parent": null,
                        "source_spans": ["$new:sp.note"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "u.ex2",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "solution",
                        "display_title": "例 1.5 公比为 3 的递推母函数求解",
                        "parent": null,
                        "source_spans": ["$new:sp.ex2"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "e.th.comb",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "组合计数与母函数" },
                            { "lang": "en", "label": "Generating Functions and Recurrences" }
                        ],
                        "aliases": ["OGF", "母函数理论"]
                    }
                },
                {
                    "local_ref": "e.concept.seq",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "concept",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "常系数线性递推数列" },
                            { "lang": "en", "label": "Constant-coefficient linear recurrence sequence" }
                        ]
                    }
                },
                {
                    "local_ref": "e.decl.pow2_rec",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "递推定义 a_0=1, a_{n+1}=2a_n" },
                            { "lang": "en", "label": "Recurrence a_0=1, a_{n+1}=2a_n" }
                        ],
                        "declaration": {
                            "declaration_kind": "definition",
                            "definiens": { "text": "$a_0 = 1,\\ a_{n+1} = 2a_n$" },
                            "guards": [{
                                "guard_id": "nat_index",
                                "predicate": { "text": "$n \\in \\mathbb{N}$" }
                            }]
                        }
                    }
                },
                {
                    "local_ref": "e.decl.pow2_closed",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "通项定理 a_n = 2^n" },
                            { "lang": "en", "label": "Closed form a_n = 2^n" }
                        ],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "$\\forall n \\in \\mathbb{N},\\ a_n = 2^n$" },
                            "guards": [{
                                "guard_id": "formal_ring_only",
                                "predicate": { "text": "在形式幂级数环 $\\mathbb{Q}[[x]]$ 内推导，不涉及实数代值" }
                            }]
                        }
                    }
                },
                {
                    "local_ref": "e.ps.pow2_closed",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "problem_schema",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "求常系数一阶线性递推通项问题型" },
                            { "lang": "en", "label": "Closed form problem for first-order linear recurrence" }
                        ],
                        "problem_schema": {
                            "parameters": [{ "name": "c", "type": "ℚ", "role": "parameter" }],
                            "assumptions": [{ "text": "$a_0 = 1,\\ a_{n+1} = c a_n$" }],
                            "task": { "text": "求通项 $a_n$ 的闭式表达" },
                            "uses_entities": ["$new:e.decl.pow2_rec"]
                        }
                    }
                },
                {
                    "local_ref": "e.obj.pow2_seq",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "mathematical_object",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "数列 (1, 2, 4, 8, ...)" },
                            { "lang": "en", "label": "Sequence 2^n" }
                        ],
                        "plain_label": "以 1 为首项公比为 2 的数列",
                        "mathematical_object": {
                            "concept": "$new:e.concept.seq",
                            "parameters": [],
                            "canonical_type": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" },
                            "defining_declaration": "$new:e.decl.pow2_rec",
                            "defining_properties": [
                                { "text": "$a_0 = 1$" },
                                { "text": "$a_{n+1} = 2 a_n$" }
                            ]
                        }
                    }
                },
                {
                    "local_ref": "e.proof.pow2_ogf",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "用普通母函数求 a_n=2^n 的证明" },
                            { "lang": "en", "label": "OGF proof of a_n=2^n" }
                        ],
                        "proof": {
                            "target_declaration": "$new:e.decl.pow2_closed",
                            "proof_strategy_kind": "generating_function",
                            "required_assumptions": [{ "text": "在 $\\mathbb{Q}[[x]]$ 中运算" }],
                            "outline_steps": [
                                { "step_id": "s1", "summary": { "text": "设 $A(x) = \\sum_{n\\ge 0} a_n x^n$" } },
                                { "step_id": "s2", "summary": { "text": "由递推得 $(1-2x)A(x)=1$" } },
                                { "step_id": "s3", "summary": { "text": "提取系数 $[x^n]A(x) = 2^n$" } }
                            ],
                            "uses_entities": ["$new:e.decl.pow2_rec"]
                        }
                    }
                },
                {
                    "local_ref": "e.method.ogf_linrec",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "常系数线性递推的普通母函数解法" },
                            { "lang": "en", "label": "OGF method for linear recurrences" }
                        ],
                        "method_pattern": {
                            "parameters": [{ "name": "k", "type": "ℕ", "role": "parameter" }],
                            "applicability_guards": [{
                                "guard_id": "finite_const_coeff",
                                "predicate": { "text": "有限阶常系数线性递推且已知初值" }
                            }],
                            "input_contract": { "text": "常系数线性递推与初值" },
                            "output_contract": { "text": "有理母函数 $P(x)/Q(x)$ 与 $[x^n]$ 通项" },
                            "skeleton_steps": [
                                { "step_id": "enc", "summary": { "text": "编码为普通母函数 $A(x)$" } },
                                { "step_id": "ext", "summary": { "text": "求形式逆并提取 $[x^n]$" } }
                            ],
                            "instance_refs": ["$new:e.proof.pow2_ogf"],
                            "trigger_cues": [{ "text": "需把移位递推转成代数方程消项" }],
                            "uses_representations": ["$new:r.fps"]
                        }
                    }
                },
                {
                    "local_ref": "ds.ch1",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "第 1 章母函数记号约定",
                        "anchor_unit": "$new:u.def",
                        "applies_to": "anchor_subtree",
                        "conventions": [{
                            "key": "sequence_index_origin",
                            "subject": "a_n",
                            "value": 0,
                            "text": "数列下标从 0 开始",
                            "evidence_spans": ["$new:sp.def"]
                        }],
                        "local_symbols": [{
                            "symbol_id": "sym_ax",
                            "symbol": "A(x)",
                            "role": "notation",
                            "meaning": "普通形式母函数",
                            "introduced_at": "$new:sp.thm"
                        }]
                    }
                },
                {
                    "local_ref": "ds.note",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "注 1.3 收敛子域约定",
                        "parent_scope": "$new:ds.ch1",
                        "anchor_unit": "$new:u.note",
                        "applies_to": "anchor_subtree",
                        "conventions": [{
                            "key": "other",
                            "subject": "x",
                            "value": "real_eval_inside_radius",
                            "text": "在 |x| < 1/2 时将 x 视为实数变量",
                            "evidence_spans": ["$new:sp.note"]
                        }],
                        "local_symbols": []
                    }
                },
                {
                    "local_ref": "r.seq",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "数列表示 R_seq" },
                            { "lang": "en", "label": "Sequence representation" }
                        ],
                        "represented_object": "$new:e.obj.pow2_seq",
                        "carrier": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" }
                    }
                },
                {
                    "local_ref": "r.fps",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "形式幂级数环 R_fps" },
                            { "lang": "en", "label": "Formal power series ring Q[[x]]" }
                        ],
                        "represented_object": "$new:e.obj.pow2_seq",
                        "carrier": { "text": "$\\mathbb{Q}[[x]]$" },
                        "default_profile": "$new:op.fps_l1"
                    }
                },
                {
                    "local_ref": "r.eval",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.th.comb",
                        "preferred_labels": [
                            { "lang": "zh", "label": "实数点态求值 R_eval" },
                            { "lang": "en", "label": "Pointwise real evaluation" }
                        ],
                        "carrier": { "text": "$\\{f: (-R, R) \\to \\mathbb{R}\\}$" }
                    }
                },
                {
                    "local_ref": "op.fps_l1",
                    "kind": "operational_profile",
                    "op": "create",
                    "payload": {
                        "representation_core": "$new:r.fps",
                        "granularity": "L1",
                        "label": "形式系数提取教学粒度",
                        "audience_kind": "learner_intro",
                        "preferred_operators": ["shift_multiply", "extract_coeff"],
                        "cost_notes": "避免过早引入复分析收敛理论"
                    }
                },
                {
                    "local_ref": "ta.ch1_fps",
                    "kind": "theory_adapter",
                    "op": "create",
                    "payload": {
                        "label": "第 1 章递推记号到形式幂级数适配器",
                        "source": "$new:ds.ch1",
                        "target_theory": "$new:e.th.comb",
                        "directionality": "bidirectional",
                        "symbol_map": [{
                            "source_symbol": "A(x)",
                            "source_symbol_id": "sym_ax",
                            "target_expr": { "text": "$\\sum_{n\\ge 0} a_n x^n$" }
                        }],
                        "assumption_map": [],
                        "preserved_properties": ["线性组合", "系数一一对应"],
                        "lost_information": []
                    }
                },
                {
                    "local_ref": "ev.src_thm",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "source_quote",
                        "supports": ["$new:e.decl.pow2_closed"],
                        "source_spans": ["$new:sp.thm"],
                        "summary": "定理 1.2 原文直接声明在 Q[[x]] 中推导"
                    }
                },
                {
                    "local_ref": "rb.fps",
                    "kind": "representation_binding",
                    "op": "create",
                    "payload": {
                        "dialect_scope": "$new:ds.ch1",
                        "representation": "$new:r.fps",
                        "symbol_map": [{
                            "symbol_id": "sym_ax",
                            "local_symbol": "A(x)",
                            "target_expr": { "text": "$\\sum_{n\\ge 0} a_n x^n$" }
                        }],
                        "theory_adapter": "$new:ta.ch1_fps",
                        "operational_profile": "$new:op.fps_l1",
                        "evidence_refs": ["$new:ev.src_thm"],
                        "status": "partially_aligned"
                    }
                },
                {
                    "local_ref": "al.sym",
                    "kind": "alignment",
                    "op": "create",
                    "payload": {
                        "source": { "dialect_scope": "$new:ds.ch1", "symbol_id": "sym_ax" },
                        "target": "$new:e.decl.pow2_closed",
                        "relation": "notation_for",
                        "source_context": { "dialect_scope": "$new:ds.ch1" },
                        "target_guards": ["formal_ring_only"],
                        "theory_adapter": "$new:ta.ch1_fps",
                        "evidence_refs": ["$new:ev.src_thm"],
                        "status": "partially_aligned",
                        "map_label": "A(x) 在形式环守卫下对应通项定理"
                    }
                }
            ]
        }),
    );
    assert_eq!(base["status"], "staged", "{base}");
    // Single-instance method_pattern MUST warn `single_instance_method_pattern`.
    assert!(
        has_diag(&base, "warn", "single_instance_method_pattern"),
        "expected single_instance_method_pattern warning: {base}"
    );
    accept_all(&fx, &base);

    let r_seq_id = staged_id(&base, "r.seq");
    let r_fps_id = staged_id(&base, "r.fps");
    let r_eval_id = staged_id(&base, "r.eval");
    let ds_ch1_id = staged_id(&base, "ds.ch1");
    let rb_fps_id = staged_id(&base, "rb.fps");
    let e_th_id = staged_id(&base, "e.th.comb");
    let e_obj_id = staged_id(&base, "e.obj.pow2_seq");
    let e_decl_closed_id = staged_id(&base, "e.decl.pow2_closed");
    let e_proof_id = staged_id(&base, "e.proof.pow2_ogf");
    let e_method_id = staged_id(&base, "e.method.ogf_linrec");
    let e_ps_id = staged_id(&base, "e.ps.pow2_closed");
    let sp_ex2_id = staged_id(&base, "sp.ex2");
    let u_ex2_id = staged_id(&base, "u.ex2");
    assert_eq!(
        graph_get(&fx, &e_ps_id)["node"]["semantic"]["semantic_kind"],
        "problem_schema"
    );

    // Verify E1 derived fields right after Stage 1 acceptance.
    let got_method_v1 = graph_get(&fx, &e_method_id);
    assert_eq!(
        got_method_v1["node"]["semantic"]["promotion_status"], "candidate_single_instance",
        "{got_method_v1}"
    );
    let got_proof_v1 = graph_get(&fx, &e_proof_id);
    assert_eq!(
        got_proof_v1["node"]["semantic"]["structural_completeness"], "outline_only",
        "{got_proof_v1}"
    );

    // Stage 2: §4 Transport + Proof steps + Macro + Inference + Eval transport + Debt + Sage-backed Counterexample.
    // Then user R4-amends `t.seq_to_fps`, D17-rejects `t.fps_to_eval_x1` (cascading debt & counterexample),
    // and accepts the split v3 keeping the formal derivation intact!
    let route = propose(
        &fx,
        json!({
            "request_id": "e5-pow2-stage2-transport",
            "rationale": "【正常建图】提交数列<->形式幂级数双程运输、宏与推理，以及条件求值运输与 x=1 反例",
            "target_object": "t.seq_to_fps",
            "serves": [inq.inquiry_id],
            "proposed_objects": [
                {
                    "local_ref": "ctx.ogf",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "dialect_scope": ds_ch1_id,
                        "representation_binding": rb_fps_id,
                        "branch_label": "形式幂级数环 Q[[x]]",
                        "introduced_locals": [{ "name": "n", "type": "ℕ", "role": "universal" }],
                        "introduced_assumptions": [],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "ex.seq",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "a_0 = 1,\\ a_{n+1} = 2 a_n",
                        "dialect_scope": ds_ch1_id,
                        "proof_context": "$new:ctx.ogf",
                        "symbol_refs": [format!("{ds_ch1_id}#sym/sym_ax")],
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "ex.fps",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "(1 - 2x) A(x) = 1",
                        "dialect_scope": ds_ch1_id,
                        "proof_context": "$new:ctx.ogf",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "ex.closed",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "a_n = 2^n",
                        "dialect_scope": ds_ch1_id,
                        "proof_context": "$new:ctx.ogf",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "st.seq",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.ogf",
                        "state_kind": "open",
                        "goals": ["$new:ex.seq"],
                        "representation_binding": rb_fps_id,
                        "label": "递推起点"
                    }
                },
                {
                    "local_ref": "st.fps",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.ogf",
                        "state_kind": "open",
                        "goals": ["$new:ex.fps"],
                        "representation_binding": rb_fps_id,
                        "label": "形式幂级数方程"
                    }
                },
                {
                    "local_ref": "st.closed",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.ogf",
                        "state_kind": "closed",
                        "goals": [],
                        "representation_binding": rb_fps_id,
                        "label": "提取系数闭环"
                    }
                },
                {
                    "local_ref": "tr.encode",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "transport_step",
                        "input_states": ["$new:st.seq"],
                        "output_states": ["$new:st.fps"],
                        "operator_label": "正向编码：数列 -> 形式幂级数",
                        "transport_ref": { "transport": "$new:t.seq_to_fps", "direction": "forward" }
                    }
                },
                {
                    "local_ref": "tr.extract",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "transport_step",
                        "input_states": ["$new:st.fps"],
                        "output_states": ["$new:st.closed"],
                        "operator_label": "回程提取：[x^n]A(x) = 2^n",
                        "transport_ref": { "transport": "$new:t.seq_to_fps", "direction": "reverse" }
                    }
                },
                {
                    "local_ref": "t.seq_to_fps",
                    "kind": "transport",
                    "op": "create",
                    "payload": {
                        "label": "普通母函数编码与系数提取回程",
                        "source_representation": r_seq_id,
                        "target_representation": r_fps_id,
                        "transport_tier": "equivalence",
                        "forward_map": { "text": "$(a_n) \\mapsto A(x) = \\sum a_n x^n$" },
                        "reverse_map": { "text": "$A(x) \\mapsto a_n = [x^n]A(x)$" },
                        "preconditions": [{
                            "guard_id": "same_ring",
                            "predicate": { "text": "系数取自同一交换环 Q" }
                        }],
                        "preserved_invariants": ["逐项相等 <-> 形式幂级数相等"],
                        "witness_transitions": ["$new:tr.encode", "$new:tr.extract"],
                        "plain_note": "初始注释"
                    }
                },
                {
                    "local_ref": "mc.ogf_shift",
                    "kind": "macro",
                    "op": "create",
                    "payload": {
                        "label": "一阶线性递推母函数移位宏",
                        "extension_kind": "bridge",
                        "parameters": [{ "name": "c", "type": "ℚ", "role": "parameter" }],
                        "contract": { "text": "$a_{n+1}=c a_n \\Rightarrow (1-cx)A(x)=a_0$" },
                        "method_pattern": e_method_id,
                        "expansion_refs": [
                            { "kind": "transport", "id": "$new:t.seq_to_fps" },
                            { "kind": "proof_transition", "id": "$new:tr.encode" }
                        ],
                        "trigger_cues": [{ "text": "特征移位消项标志 E5_TRIGGER_CUE" }],
                        "scope": "theory"
                    }
                },
                {
                    "local_ref": "inf.ogf",
                    "kind": "inference",
                    "op": "create",
                    "payload": {
                        "representation": r_fps_id,
                        "conclusion": "$new:st.seq",
                        "premises": ["$new:st.fps"],
                        "aggregation": "AND",
                        "level": "macro_level",
                        "macro_ref": "$new:mc.ogf_shift",
                        "operator_label": "应用母函数移位宏",
                        "witness_transition": "$new:tr.encode"
                    }
                },
                {
                    "local_ref": "t.fps_to_eval_x1",
                    "kind": "transport",
                    "op": "create",
                    "payload": {
                        "label": "形式幂级数 -> 实数点态求值（仅 |x|<1/2）",
                        "source_representation": r_fps_id,
                        "target_representation": r_eval_id,
                        "transport_tier": "goal_reduction",
                        "forward_map": { "text": "在 |x| < 1/2 处取收敛和 1/(1-2x)" },
                        "reverse_map": null,
                        "preconditions": [{
                            "guard_id": "radius_half",
                            "predicate": { "text": "$|x| < 1/2$" }
                        }],
                        "lost_information": [{
                            "short": "收敛半径外无法代值",
                            "claim": "x=1 不能代值求和得 -1",
                            "direction": "source_has_target_lacks"
                        }],
                        "exclusions": [{
                            "case": { "text": "x = 1" },
                            "kind": "diverges",
                            "reason": "违背 |x| < 1/2，部分和发散",
                            "evidence_refs": ["$new:ev.x_eq_1"]
                        }]
                    }
                },
                {
                    "local_ref": "debt.conv_radius",
                    "kind": "debt",
                    "op": "create",
                    "payload": {
                        "debt_kind": "proof_debt",
                        "attached_to": "$new:t.fps_to_eval_x1",
                        "status": "open",
                        "obligation": "证明 |x|<1/2 时绝对收敛于 1/(1-2x)",
                        "quantifier": "∀ x ∈ ℝ, |x| < 1/2",
                        "failure_mode": "transport"
                    }
                },
                {
                    "local_ref": "ev.x_eq_1",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "counterexample",
                        "supports": ["$new:t.fps_to_eval_x1"],
                        "refutation_scope": "transport_direction",
                        "broken_guards": ["radius_half"],
                        "witness_summary": {
                            "assignment": { "x": "1" },
                            "expected_if_valid": "-1",
                            "actual": "部分和 2^{N+1}-1 -> +infty"
                        },
                        "receipt_refs": [{
                            "kind": "sage_receipt",
                            "id": sage_receipt_id
                        }],
                        "caveats": ["仅否定 x=1 代值，不否定形式推导 a_n = 2^n"]
                    }
                }
            ]
        }),
    );
    assert_eq!(route["status"], "staged", "{route}");

    let route_cs = route["change_set_id"].as_str().unwrap().to_owned();
    let t_seq_id = staged_id(&route, "t.seq_to_fps");
    let t_eval_id = staged_id(&route, "t.fps_to_eval_x1");
    let mc_id = staged_id(&route, "mc.ogf_shift");
    let inf_id = staged_id(&route, "inf.ogf");
    let tr_encode_id = staged_id(&route, "tr.encode");
    let tr_extract_id = staged_id(&route, "tr.extract");
    let st_seq_id = staged_id(&route, "st.seq");
    let st_closed_id = staged_id(&route, "st.closed");

    // User directly amends `t.seq_to_fps.plain_note` via R4 -> v2 (`user:amend`).
    let q_v1 = list_queue(&fx.root, INV, Default::default()).unwrap();
    let v1_entry = q_v1
        .items
        .iter()
        .find(|i| i.change_set_id == route_cs)
        .unwrap();
    let mut edited_t = v1_entry.proposal["proposed_objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["local_ref"] == "t.seq_to_fps")
        .unwrap()
        .clone();
    edited_t["payload"]["plain_note"] = json!("用户确认：此双程运输纯形式成立，无需收敛半径");
    let amend_rcpt = amend_item(
        &fx.root,
        INV,
        ChangeSetSelection {
            change_set_id: route_cs.clone(),
            version: v1_entry.version,
            proposal_fingerprint: v1_entry.proposal_fingerprint.clone(),
        },
        "t.seq_to_fps".into(),
        edited_t,
        Some("强调纯形式双程性质".into()),
    )
    .unwrap();
    assert_eq!(amend_rcpt.version, 2);
    assert!(!amend_rcpt.identity_changed);

    // User D17-rejects `t.fps_to_eval_x1` -> `debt.conv_radius` & `ev.x_eq_1` cascade cleanly,
    // while `t.seq_to_fps` + formal derivation split cleanly into v3 (`system:split`)!
    let reject_rcpt = reject_items(
        &fx.root,
        INV,
        ChangeSetSelection {
            change_set_id: route_cs.clone(),
            version: amend_rcpt.version,
            proposal_fingerprint: amend_rcpt.proposal_fingerprint.clone(),
        },
        vec!["t.fps_to_eval_x1".into()],
        Some("暂拒实数代值运输，保留纯形式推导".into()),
        false,
    )
    .unwrap();
    assert!(
        reject_rcpt
            .rejected_refs
            .contains(&"t.fps_to_eval_x1".to_owned())
    );
    assert!(
        reject_rcpt
            .rejected_refs
            .contains(&"debt.conv_radius".to_owned())
    );
    assert!(reject_rcpt.rejected_refs.contains(&"ev.x_eq_1".to_owned()));
    assert!(
        !reject_rcpt
            .rejected_refs
            .contains(&"t.seq_to_fps".to_owned())
    );
    assert_eq!(reject_rcpt.split_version, Some(3));

    // Accept v3 (the surviving formal derivation + user-amended `t.seq_to_fps`).
    let q_v3 = list_queue(&fx.root, INV, Default::default()).unwrap();
    let v3_entry = q_v3
        .items
        .iter()
        .find(|i| i.change_set_id == route_cs && i.version == 3)
        .unwrap();
    let v3_sel = ChangeSetSelection {
        change_set_id: route_cs.clone(),
        version: 3,
        proposal_fingerprint: v3_entry.proposal_fingerprint.clone(),
    };
    let v3_plan = plan_batch(&fx.root, INV, vec![v3_sel]).unwrap();
    accept_batch(
        &fx.root,
        INV,
        v3_plan.selections,
        v3_plan.base_commit,
        v3_plan.batch_plan_fingerprint,
    )
    .unwrap();

    // Verify rejected `t.fps_to_eval_x1` is NOT in accepted head, while `t.seq_to_fps` IS active
    // with user amendment ownership and `trust.proof == none`!
    assert_eq!(graph_get(&fx, &t_eval_id)["status"], "not_found");
    let got_t = graph_get(&fx, &t_seq_id);
    assert_eq!(got_t["status"], "ok", "{got_t}");
    assert_eq!(
        got_t["node"]["semantic"]["plain_note"],
        "用户确认：此双程运输纯形式成立，无需收敛半径"
    );
    assert_eq!(got_t["node"]["semantic"]["trust"]["proof"], "none");

    // Stage 3: Upgrade `e.proof.pow2_ogf` (attach transition_refs + terminal_state_refs + inference_refs)
    // and add 2nd independent instance (`u.ex2`) to `e.method.ogf_linrec` -> promotes to `promoted_multi_instance`!
    let store_mid = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    let snap_mid = store_mid.map_edit_snapshot().unwrap();
    let rev_of = |id: &str| {
        snap_mid
            .objects
            .iter()
            .find(|o| o.object_id == id)
            .unwrap()
            .revision
            .clone()
    };
    let upgrade = propose(
        &fx,
        json!({
            "request_id": "e5-pow2-stage3-upgrade",
            "rationale": "【正常建图】为证明挂载过渡/推理，并为方法模式补第二个独立实例促发升格",
            "target_object": e_method_id,
            "serves": [inq.inquiry_id],
            "proposed_objects": [
                {
                    "local_ref": "ed.proof",
                    "kind": "semantic_entity",
                    "op": "edit",
                    "target_id": e_proof_id,
                    "expected_revision": rev_of(&e_proof_id),
                    "changes": {
                        "transition_refs": [tr_encode_id, tr_extract_id],
                        "terminal_state_refs": [st_closed_id],
                        "inference_refs": [inf_id]
                    }
                },
                {
                    "local_ref": "ed.method",
                    "kind": "semantic_entity",
                    "op": "edit",
                    "target_id": e_method_id,
                    "expected_revision": rev_of(&e_method_id),
                    "changes": {
                        "instance_refs": [e_proof_id, u_ex2_id],
                        "macro_refs": [mc_id]
                    }
                },
                {
                    "local_ref": "e.proof.pow2_closed_dag",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": e_th_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "带起点状态的完整母函数证明" },
                            { "lang": "en", "label": "Rooted OGF proof of a_n=2^n" }
                        ],
                        "proof": {
                            "target_declaration": e_decl_closed_id,
                            "proof_strategy_kind": "generating_function",
                            "root_state": st_seq_id,
                            "transition_refs": [tr_encode_id, tr_extract_id],
                            "terminal_state_refs": [st_closed_id],
                            "inference_refs": [inf_id]
                        }
                    }
                }
            ]
        }),
    );
    assert_eq!(upgrade["status"], "staged", "{upgrade}");
    assert!(
        !has_diag(&upgrade, "warn", "single_instance_method_pattern"),
        "2 independent instances should clear single_instance_method_pattern: {upgrade}"
    );
    accept_all(&fx, &upgrade);
    let e_proof_closed_id = staged_id(&upgrade, "e.proof.pow2_closed_dag");

    // Stage 4: R3 object-level receipt covering `t.seq_to_fps` + lens check + fresh-store restart readback!
    let rcpt = inquiries::create_receipt(
        &fx.root,
        &NewReceipt {
            inquiry_id: inq.inquiry_id.clone(),
            form: ReceiptForm::ExplainBack,
            body: "数列与形式幂级数是一一对应的双程编码，x=1 代值失败只影响解析求值。".into(),
            source: ReceiptSource::Typed,
            covers: vec![],
            covered_objects: vec![t_seq_id.clone()],
            referenced_shelf_paths: vec![],
            self_assessment: Some(SelfAssessment::Understood),
        },
    )
    .unwrap();
    assert_eq!(rcpt.covered_objects.len(), 1);
    assert_eq!(rcpt.covered_objects[0].object_id, t_seq_id);

    let board = inquiries::board(&fx.root).unwrap();
    let inq_view = board
        .inquiries
        .iter()
        .find(|v| v.inquiry.inquiry_id == inq.inquiry_id)
        .unwrap();
    assert!(
        inq_view
            .serving
            .iter()
            .any(|s| s.accepted_objects.contains(&t_seq_id)),
        "R3 lens must include accepted t.seq_to_fps"
    );
    assert!(
        !inq_view
            .serving
            .iter()
            .any(|s| s.accepted_objects.contains(&t_eval_id)),
        "R3 lens must exclude rejected t.fps_to_eval_x1"
    );

    // Restart readback via fresh MCP server & fresh DesktopService.
    let got_method_v2 = graph_get(&fx, &e_method_id);
    assert_eq!(
        got_method_v2["node"]["semantic"]["promotion_status"], "promoted_multi_instance",
        "{got_method_v2}"
    );
    let got_proof_v2 = graph_get(&fx, &e_proof_id);
    assert_eq!(
        got_proof_v2["node"]["semantic"]["structural_completeness"], "transition_partial",
        "{got_proof_v2}"
    );
    let got_proof_closed = graph_get(&fx, &e_proof_closed_id);
    assert_eq!(
        got_proof_closed["node"]["semantic"]["structural_completeness"], "transition_closed",
        "{got_proof_closed}"
    );
    assert_eq!(
        got_proof_closed["node"]["semantic"]["trust"]["proof"], "none",
        "structural closure must never elevate trust.proof: {got_proof_closed}"
    );
    let got_mc = graph_get(&fx, &mc_id);
    assert_eq!(got_mc["node"]["reuse_sites"], json!([inf_id]), "{got_mc}");
    assert_eq!(
        got_mc["node"]["extension_event"]["derivation"], "map_object_revision",
        "{got_mc}"
    );
    let got_inf = graph_get(&fx, &inf_id);
    assert_eq!(
        got_inf["node"]["direction_semantics"]["certificate_direction"],
        "premises_to_goal"
    );
    assert_eq!(
        got_inf["node"]["direction_semantics"]["search_direction"],
        "goal_to_premises"
    );
    assert_eq!(
        got_inf["node"]["semantic"]["certification_status"],
        "candidate"
    );

    // Neighborhood & workspace.search readback (including macro E-H2 trigger_cues search!).
    let nb_t = graph_neighborhood(&fx, &t_seq_id, "semantic_only", 1);
    let edge_rels: Vec<&str> = nb_t["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["relation"].as_str())
        .collect();
    assert!(edge_rels.contains(&"transports_from"), "{nb_t}");
    assert!(edge_rels.contains(&"transports_to"), "{nb_t}");

    let hit_mc = workspace_search(&fx, "E5_TRIGGER_CUE", json!(["macro"]), None);
    let mc_hits: Vec<&str> = hit_mc["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["hits"].as_array().into_iter().flatten())
        .filter_map(|h| h["id"].as_str())
        .collect();
    assert!(
        mc_hits.contains(&mc_id.as_str()),
        "macro trigger_cues search: {hit_mc}"
    );

    let hit_mo = workspace_search(
        &fx,
        "公比为 2",
        json!(["semantic_entity"]),
        Some("mathematical_object"),
    );
    let mo_hits: Vec<&str> = hit_mo["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["hits"].as_array().into_iter().flatten())
        .filter_map(|h| h["id"].as_str())
        .collect();
    assert!(
        mo_hits.contains(&e_obj_id.as_str()),
        "mathematical_object search: {hit_mo}"
    );

    // Desktop SemanticObjectDetail ownership & reuse_sites readback.
    let svc = desktop_service(&fx);
    let detail_t = semantic::object_detail_with_scope(&svc, &t_seq_id, false).unwrap();
    let own = detail_t.ownership.expect("ownership badge expected");
    assert_eq!(own.decision_mode, "accepted_with_amendment");
    assert_eq!(own.amended_fields, vec!["plain_note"]);
    let detail_mc = semantic::object_detail_with_scope(&svc, &mc_id, false).unwrap();
    assert_eq!(detail_mc.reuse_sites, Some(vec![inf_id.clone()]));

    // Stage 5: Negative guards across E1 / E3 / E4!
    let store_now = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    let snap_now = store_now.map_edit_snapshot().unwrap();
    let cur_rev = |id: &str| {
        snap_now
            .objects
            .iter()
            .find(|o| o.object_id == id)
            .unwrap()
            .revision
            .clone()
    };

    // (a) Same representation transport + equivalence without reverse_map.
    let bad_t = propose(
        &fx,
        json!({
            "request_id": "e5-neg-transport",
            "rationale": "非法等价运输",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "t.bad",
                "kind": "transport",
                "op": "create",
                "payload": {
                    "label": "自运输缺逆映射",
                    "source_representation": r_fps_id,
                    "target_representation": r_fps_id,
                    "transport_tier": "equivalence",
                    "forward_map": { "text": "id" },
                    "reverse_map": null
                }
            }]
        }),
    );
    assert_eq!(bad_t["status"], "blocked", "{bad_t}");
    assert!(has_diag(&bad_t, "error", "same_representation_transport"));
    assert!(has_diag(&bad_t, "error", "missing_reverse_map"));

    // (b) Contradictory bidirectional adapter with lost_information and no inverse_guards.
    let bad_ta = propose(
        &fx,
        json!({
            "request_id": "e5-neg-adapter",
            "rationale": "无条件双向反转",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ta.bad",
                "kind": "theory_adapter",
                "op": "create",
                "payload": {
                    "label": "非法双向适配器",
                    "source": ds_ch1_id,
                    "target_theory": e_th_id,
                    "directionality": "bidirectional",
                    "symbol_map": [{ "source_symbol": "x", "target_expr": { "text": "$x$" } }],
                    "lost_information": [{ "short": "丢收敛域", "claim": "丢失边界", "direction": "source_has_target_lacks" }],
                    "inverse_guards": []
                }
            }]
        }),
    );
    assert_eq!(bad_ta["status"], "blocked", "{bad_ta}");
    assert!(has_diag(&bad_ta, "error", "contradictory_bidirectionality"));

    // (c) Forbidden evidence kind (`human_review`) & computation without `sage_receipt`.
    let bad_ev_kind = propose(
        &fx,
        json!({
            "request_id": "e5-neg-evidence-kind",
            "rationale": "伪造人工审核证据",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ev.forb",
                "kind": "evidence",
                "op": "create",
                "payload": {
                    "evidence_kind": "human_review",
                    "supports": [e_obj_id],
                    "summary": "假装人工审核"
                }
            }]
        }),
    );
    assert_eq!(bad_ev_kind["status"], "blocked", "{bad_ev_kind}");
    assert!(
        has_diag(&bad_ev_kind, "error", "forbidden_evidence_kind"),
        "{bad_ev_kind}"
    );

    let bad_ev_receipt = propose(
        &fx,
        json!({
            "request_id": "e5-neg-evidence-receipt",
            "rationale": "无回执计算证据",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ev.noreceipt",
                "kind": "evidence",
                "op": "create",
                "payload": {
                    "evidence_kind": "computation",
                    "supports": [e_obj_id],
                    "summary": "无回执计算"
                }
            }]
        }),
    );
    assert_eq!(bad_ev_receipt["status"], "blocked", "{bad_ev_receipt}");
    assert!(
        has_diag(&bad_ev_receipt, "error", "missing_verified_receipt"),
        "{bad_ev_receipt}"
    );

    // (d) E-H1 invalid_guard_ref on counterexample.
    let bad_guard = propose(
        &fx,
        json!({
            "request_id": "e5-neg-guard",
            "rationale": "指向不存在的 guard_id",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ev.bad_guard",
                "kind": "evidence",
                "op": "create",
                "payload": {
                    "evidence_kind": "counterexample",
                    "supports": [t_seq_id],
                    "refutation_scope": "transport_direction",
                    "broken_guards": ["nonexistent_guard"],
                    "witness_summary": { "assignment": { "x": "1" }, "expected_if_valid": "0", "actual": "1" }
                }
            }]
        }),
    );
    assert_eq!(bad_guard["status"], "blocked", "{bad_guard}");
    assert!(has_diag(&bad_guard, "error", "invalid_guard_ref"));

    // (e) RepresentationCore carrier identity_field_edit (compile stage)
    //     + Unexpandable macro & Scope cycle (post-apply graph validation).
    let bad_identity = propose(
        &fx,
        json!({
            "request_id": "e5-neg-identity",
            "rationale": "尝试修改表示核身份字段 carrier",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ed.carrier",
                "kind": "representation_core",
                "op": "edit",
                "target_id": r_fps_id,
                "expected_revision": cur_rev(&r_fps_id),
                "changes": { "carrier": { "text": "$\\mathbb{C}[[x]]$" } }
            }]
        }),
    );
    assert_eq!(bad_identity["status"], "blocked", "{bad_identity}");
    assert!(
        has_diag(&bad_identity, "error", "identity_field_edit"),
        "{bad_identity}"
    );

    let bad_graph = propose(
        &fx,
        json!({
            "request_id": "e5-neg-graph",
            "rationale": "不可展开宏 + 作用域成环",
            "serves": "exploration",
            "proposed_objects": [
                {
                    "local_ref": "mc.empty",
                    "kind": "macro",
                    "op": "create",
                    "payload": {
                        "label": "空壳宏",
                        "extension_kind": "schema",
                        "parameters": [],
                        "contract": { "text": "P" },
                        "expansion_refs": [],
                        "scope": "theory"
                    }
                },
                {
                    "local_ref": "ds.loop",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "自环约定卡",
                        "parent_scope": "$new:ds.loop",
                        "anchor_unit": u_ex2_id,
                        "applies_to": "anchor_subtree",
                        "conventions": [{
                            "key": "other",
                            "subject": "loop",
                            "value": "x",
                            "text": "自环测试",
                            "evidence_spans": [sp_ex2_id]
                        }],
                        "local_symbols": []
                    }
                }
            ]
        }),
    );
    assert_eq!(bad_graph["status"], "blocked", "{bad_graph}");
    assert!(
        has_diag(&bad_graph, "error", "unexpandable_macro"),
        "{bad_graph}"
    );
    assert!(has_diag(&bad_graph, "error", "scope_cycle"), "{bad_graph}");
}

/// Full §5 ($ax = b$: $a = 0$ vs $a \ne 0$) branching proof verification covering:
/// - Multi-branch `ProofContext` isolation + `effective_assumptions` materialization
/// - `case_split` 1→2 `ProofTransition`, `used_assumptions` + E-H3 `instantiations`
/// - Multi-premise AND `Inference` (`direction_semantics`, `certification_status == "candidate"`)
/// - Structural illegal (`assumption_out_of_scope` on sibling branch) vs structurally legal
///   missing guard (`tr.naive_div` + `Debt(assumption_debt, failure_mode="branch")`) vs
///   missing formal certificate (`trust.proof == none`, `certification_status == "candidate"`)
/// - Immutable `ProofContext` / `ProofState` edit rejection, `context_cycle`,
///   `self_cyclic_inference`, `cross_representation_inference`, `forbidden_server_field`
/// - Restart readback: `heuristic` collapses proof-local while `proof_local` expands all branches.
#[test]
fn e5_ax_eq_b_branching_proof_isolation_and_certificate_separation() {
    let fx = fixture();
    let q_ex4 = "例 1.4（线性方程分情况）：在实数域中解 $ax = b$，须区分 $a = 0$ 与 $a \\ne 0$。";

    // Stage 1: Foundation (`u.ex4`, `ds.real`, `e.th.alg`, `r.real`, `r.other`, `rb.real`, `rb.other`).
    let setup = propose(
        &fx,
        json!({
            "request_id": "e5-axb-setup",
            "rationale": "【正常建图】建立 ax=b 分支证明的理论、方言卡与表示核",
            "serves": "exploration",
            "proposed_objects": [
                span_item(&fx, "sp.ex4", q_ex4),
                {
                    "local_ref": "u.ex4",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "example",
                        "display_title": "例 1.4 线性方程 ax=b",
                        "parent": null,
                        "source_spans": ["$new:sp.ex4"],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "ds.real",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "实数域记号",
                        "anchor_unit": "$new:u.ex4",
                        "applies_to": "anchor_subtree",
                        "conventions": [{
                            "key": "other",
                            "subject": "a,b,x",
                            "value": "real",
                            "text": "a, b, x 均为实数",
                            "evidence_spans": ["$new:sp.ex4"]
                        }],
                        "local_symbols": []
                    }
                },
                {
                    "local_ref": "e.th.alg",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "初等代数与线性方程" },
                            { "lang": "en", "label": "Elementary Algebra" }
                        ],
                        "aliases": ["Linear Equation"]
                    }
                },
                {
                    "local_ref": "r.real",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.th.alg",
                        "preferred_labels": [
                            { "lang": "zh", "label": "实数域算术" },
                            { "lang": "en", "label": "Real field arithmetic" }
                        ],
                        "carrier": { "text": "$\\mathbb{R}$" }
                    }
                },
                {
                    "local_ref": "r.other",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.th.alg",
                        "preferred_labels": [
                            { "lang": "zh", "label": "矩阵表示" },
                            { "lang": "en", "label": "Matrix representation" }
                        ],
                        "carrier": { "text": "$M_{1\\times 1}(\\mathbb{R})$" }
                    }
                },
                {
                    "local_ref": "rb.real",
                    "kind": "representation_binding",
                    "op": "create",
                    "payload": {
                        "dialect_scope": "$new:ds.real",
                        "representation": "$new:r.real",
                        "symbol_map": [{
                            "local_symbol": "a,b,x",
                            "target_expr": { "text": "$a,b,x \\in \\mathbb{R}$" }
                        }],
                        "evidence_spans": ["$new:sp.ex4"],
                        "status": "partially_aligned"
                    }
                },
                {
                    "local_ref": "rb.other",
                    "kind": "representation_binding",
                    "op": "create",
                    "payload": {
                        "dialect_scope": "$new:ds.real",
                        "representation": "$new:r.other",
                        "symbol_map": [{
                            "local_symbol": "a,b,x",
                            "target_expr": { "text": "$[a],[b],[x] \\in M_{1\\times 1}(\\mathbb{R})$" }
                        }],
                        "evidence_spans": ["$new:sp.ex4"],
                        "status": "partially_aligned"
                    }
                }
            ]
        }),
    );
    assert_eq!(setup["status"], "staged", "{setup}");
    accept_all(&fx, &setup);

    let ds_real_id = staged_id(&setup, "ds.real");
    let r_real_id = staged_id(&setup, "r.real");
    let r_other_id = staged_id(&setup, "r.other");
    let rb_real_id = staged_id(&setup, "rb.real");
    let rb_other_id = staged_id(&setup, "rb.other");

    // Stage 2: Valid §5 dual-branch proof + structurally legal unguarded `tr.naive_div` with Debt.
    let branches = propose(
        &fx,
        json!({
            "request_id": "e5-axb-branches",
            "rationale": "【正常建图】在实数域对 ax=b 按 a=0 与 a!=0 分支，并区分缺条件挂账与缺形式证书",
            "target_object": "inf.ax_b_join",
            "serves": "exploration",
            "proposed_objects": [
                {
                    "local_ref": "ctx.root",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": null,
                        "dialect_scope": ds_real_id,
                        "representation_binding": rb_real_id,
                        "branch_label": "root",
                        "introduced_locals": [
                            { "name": "a", "type": "ℝ", "role": "parameter" },
                            { "name": "b", "type": "ℝ", "role": "parameter" },
                            { "name": "x", "type": "ℝ", "role": "universal" }
                        ],
                        "introduced_assumptions": [],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "ctx.zero",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.root",
                        "dialect_scope": ds_real_id,
                        "representation_binding": rb_real_id,
                        "branch_label": "a = 0",
                        "introduced_locals": [],
                        "introduced_assumptions": [{
                            "assumption_id": "a_eq_0",
                            "surface_statement": { "text": "$a = 0$" },
                            "explicitness": "explicit"
                        }],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "ctx.nonzero",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.root",
                        "dialect_scope": ds_real_id,
                        "representation_binding": rb_real_id,
                        "branch_label": "a != 0",
                        "introduced_locals": [],
                        "introduced_assumptions": [{
                            "assumption_id": "a_ne_0",
                            "surface_statement": { "text": "$a \\ne 0$" },
                            "explicitness": "explicit"
                        }],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "expr.goal_root",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "ax = b",
                        "dialect_scope": ds_real_id,
                        "proof_context": "$new:ctx.root",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "expr.goal_zero",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "0 = b",
                        "dialect_scope": ds_real_id,
                        "proof_context": "$new:ctx.zero",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "expr.goal_nonzero",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "x = b / a",
                        "dialect_scope": ds_real_id,
                        "proof_context": "$new:ctx.nonzero",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "st.root",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.root",
                        "state_kind": "open",
                        "goals": ["$new:expr.goal_root"],
                        "representation_binding": rb_real_id
                    }
                },
                {
                    "local_ref": "st.zero",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.zero",
                        "state_kind": "open",
                        "goals": ["$new:expr.goal_zero"],
                        "representation_binding": rb_real_id
                    }
                },
                {
                    "local_ref": "st.nonzero_in",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.nonzero",
                        "state_kind": "open",
                        "goals": ["$new:expr.goal_root"],
                        "representation_binding": rb_real_id
                    }
                },
                {
                    "local_ref": "st.nonzero_out",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": {
                        "context": "$new:ctx.nonzero",
                        "state_kind": "open",
                        "goals": ["$new:expr.goal_nonzero"],
                        "representation_binding": rb_real_id
                    }
                },
                {
                    "local_ref": "tr.split_a",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "case_split",
                        "input_states": ["$new:st.root"],
                        "output_states": ["$new:st.zero", "$new:st.nonzero_in"],
                        "operator_label": "按 a = 0 / a != 0 分情况"
                    }
                },
                {
                    "local_ref": "tr.div_a",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "apply",
                        "input_states": ["$new:st.nonzero_in"],
                        "output_states": ["$new:st.nonzero_out"],
                        "operator_label": "同除以 a（使用 a_ne_0）",
                        "used_assumptions": [{ "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }],
                        "instantiations": [{ "binder": "a", "value_expr": "a != 0", "note": "仅在非零分支取倒数" }]
                    }
                },
                {
                    "local_ref": "tr.naive_div",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "apply",
                        "input_states": ["$new:st.root"],
                        "output_states": ["$new:st.nonzero_out"],
                        "operator_label": "直接两边同除以 a（未检查 a != 0）",
                        "used_assumptions": []
                    }
                },
                {
                    "local_ref": "debt.naive_div",
                    "kind": "debt",
                    "op": "create",
                    "payload": {
                        "debt_kind": "assumption_debt",
                        "attached_to": "$new:tr.naive_div",
                        "status": "open",
                        "obligation": "需保证 a != 0",
                        "quantifier": "∀ a ∈ ℝ",
                        "failure_mode": "branch"
                    }
                },
                {
                    "local_ref": "inf.ax_b_join",
                    "kind": "inference",
                    "op": "create",
                    "payload": {
                        "representation": r_real_id,
                        "conclusion": "$new:st.root",
                        "premises": ["$new:st.zero", "$new:st.nonzero_in"],
                        "aggregation": "AND",
                        "level": "tactic_level",
                        "operator_label": "分情况汇合",
                        "witness_transition": "$new:tr.split_a"
                    }
                }
            ]
        }),
    );
    assert_eq!(branches["status"], "staged", "{branches}");
    accept_all(&fx, &branches);

    let ctx_zero_id = staged_id(&branches, "ctx.zero");
    let ctx_nonzero_id = staged_id(&branches, "ctx.nonzero");
    let st_root_id = staged_id(&branches, "st.root");
    let st_zero_id = staged_id(&branches, "st.zero");
    let st_nz_out_id = staged_id(&branches, "st.nonzero_out");
    let tr_naive_id = staged_id(&branches, "tr.naive_div");
    let inf_join_id = staged_id(&branches, "inf.ax_b_join");

    // Verify sibling branch assumption isolation & missing certificate separation on reopen!
    let got_zero = graph_get(&fx, &ctx_zero_id);
    let eff_zero: Vec<&str> = got_zero["node"]["effective_assumptions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["assumption_id"].as_str())
        .collect();
    assert_eq!(eff_zero, vec!["a_eq_0"], "{got_zero}");

    let got_nz = graph_get(&fx, &ctx_nonzero_id);
    let eff_nz: Vec<&str> = got_nz["node"]["effective_assumptions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["assumption_id"].as_str())
        .collect();
    assert_eq!(eff_nz, vec!["a_ne_0"], "{got_nz}");

    let got_inf = graph_get(&fx, &inf_join_id);
    assert_eq!(got_inf["node"]["semantic"]["trust"]["proof"], "none");
    assert_eq!(
        got_inf["node"]["semantic"]["certification_status"],
        "candidate"
    );

    // Verify `heuristic` collapses proof-local while `proof_local` expands premises/debts!
    let nb_heur = graph_neighborhood(&fx, &r_real_id, "heuristic", 2);
    assert!(
        !nb_heur["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == inf_join_id || n["id"] == ctx_zero_id),
        "heuristic preset must collapse proof-local internals: {nb_heur}"
    );
    let nb_pl = graph_neighborhood(&fx, &inf_join_id, "proof_local", 2);
    let pl_ids: Vec<&str> = nb_pl["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["id"].as_str())
        .collect();
    assert!(pl_ids.contains(&st_root_id.as_str()), "{nb_pl}");
    assert!(pl_ids.contains(&st_zero_id.as_str()), "{nb_pl}");
    assert!(pl_ids.contains(&tr_naive_id.as_str()), "{nb_pl}");

    // Negative 1 (§5.2): sibling branch smuggling `a_ne_0` inside `st.zero` -> `assumption_out_of_scope`!
    let bad_sibling = propose(
        &fx,
        json!({
            "request_id": "e5-axb-bad-sibling",
            "rationale": "在 a=0 分支偷用 a!=0 假设",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "tr.bad_div",
                "kind": "proof_transition",
                "op": "create",
                "payload": {
                    "transition_kind": "apply",
                    "input_states": [st_zero_id],
                    "output_states": [st_nz_out_id],
                    "operator_label": "非法偷用兄弟假设",
                    "used_assumptions": [{ "proof_context": ctx_nonzero_id, "assumption_id": "a_ne_0" }]
                }
            }]
        }),
    );
    assert_eq!(bad_sibling["status"], "blocked", "{bad_sibling}");
    assert!(
        bad_sibling["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["level"] == "error"
                && d["code"] == "assumption_out_of_scope"
                && d["local_ref"] == "tr.bad_div"),
        "{bad_sibling}"
    );

    // Negative 2: immutable `edit` on `proof_context` / `proof_state`, `context_cycle`,
    // `self_cyclic_inference`, `cross_representation_inference`, `typechecked`, `trust` claim.
    let store_now = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    let snap_now = store_now.map_edit_snapshot().unwrap();
    let cur_rev = |id: &str| {
        snap_now
            .objects
            .iter()
            .find(|o| o.object_id == id)
            .unwrap()
            .revision
            .clone()
    };
    let bad_compile = propose(
        &fx,
        json!({
            "request_id": "e5-axb-neg-compile",
            "rationale": "不可变对象 edit + 伪造 trust 保留字段",
            "serves": "exploration",
            "proposed_objects": [
                {
                    "local_ref": "ed.ctx",
                    "kind": "proof_context",
                    "op": "edit",
                    "target_id": ctx_zero_id,
                    "expected_revision": cur_rev(&ctx_zero_id),
                    "changes": { "branch_label": "modified" }
                },
                {
                    "local_ref": "ed.st",
                    "kind": "proof_state",
                    "op": "edit",
                    "target_id": st_zero_id,
                    "expected_revision": cur_rev(&st_zero_id),
                    "changes": { "state_kind": "closed" }
                },
                {
                    "local_ref": "ex.trust",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "x=0",
                        "dialect_scope": ds_real_id,
                        "candidate_status": "parsed",
                        "trust": { "proof": "verified" }
                    }
                }
            ]
        }),
    );
    assert_eq!(bad_compile["status"], "blocked", "{bad_compile}");
    assert!(
        has_diag(&bad_compile, "error", "operation_not_supported"),
        "{bad_compile}"
    );
    assert!(
        has_diag(&bad_compile, "error", "forbidden_trust_claim"),
        "{bad_compile}"
    );

    let bad_typechecked = propose(
        &fx,
        json!({
            "request_id": "e5-axb-neg-typechecked",
            "rationale": "尝试直接把 expression_candidate 写成服务端保留状态 typechecked",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ex.tc",
                "kind": "expression_candidate",
                "op": "create",
                "payload": {
                    "surface_latex": "x=0",
                    "dialect_scope": ds_real_id,
                    "candidate_status": "typechecked"
                }
            }]
        }),
    );
    assert_eq!(bad_typechecked["status"], "blocked", "{bad_typechecked}");
    assert!(
        has_diag(&bad_typechecked, "error", "forbidden_candidate_status"),
        "{bad_typechecked}"
    );

    let bad_cycles = propose(
        &fx,
        json!({
            "request_id": "e5-axb-neg-cycles",
            "rationale": "上下文成环 + 自环推理 + 跨表示推理",
            "serves": "exploration",
            "proposed_objects": [
                {
                    "local_ref": "ctx.cycle",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.cycle",
                        "dialect_scope": ds_real_id,
                        "branch_label": "self-loop",
                        "introduced_locals": [],
                        "introduced_assumptions": [],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "inf.self",
                    "kind": "inference",
                    "op": "create",
                    "payload": {
                        "representation": r_real_id,
                        "conclusion": st_root_id,
                        "premises": [st_root_id],
                        "aggregation": "AND",
                        "level": "tactic_level",
                        "operator_label": "自环推理"
                    }
                },
                {
                    "local_ref": "inf.cross",
                    "kind": "inference",
                    "op": "create",
                    "payload": {
                        "representation": r_other_id,
                        "conclusion": st_root_id,
                        "premises": [st_zero_id],
                        "aggregation": "AND",
                        "level": "tactic_level",
                        "operator_label": "跨表示推理"
                    }
                }
            ]
        }),
    );
    assert_eq!(bad_cycles["status"], "blocked", "{bad_cycles}");
    assert!(
        has_diag(&bad_cycles, "error", "context_cycle"),
        "{bad_cycles}"
    );
    assert!(
        has_diag(&bad_cycles, "error", "self_cyclic_inference"),
        "{bad_cycles}"
    );
    assert!(
        has_diag(&bad_cycles, "error", "cross_representation_inference"),
        "{bad_cycles}"
    );
    let _ = rb_other_id;
}

/// Governance & consistency verification (§6.3):
/// - Same `request_id` idempotent replay vs mutated-payload conflict
/// - Stale `expected_revision` / stale `base_commit` OCC conflict (writes nothing)
/// - Partial accept across fragment ref (`$new:ds1#sym/x`) -> `system:split` v2 ->
///   R4 `user:amend` v3 on split remainder -> accept -> D18 `overrides_user_amendment`
/// - Legacy pre-R4 SQLite decision row (`receipt_json = NULL`) opens cleanly with fallback ownership.
#[test]
fn e5_governance_idempotency_occ_split_amend_d18_and_legacy_open() {
    let fx = fixture();
    let q1 = "定义 1.1（几何递推数列）：设 $a_0 = 1$，$a_{n+1} = 2a_n$（$n \\ge 0$）。";

    let body = json!({
        "request_id": "e5-gov-idemp-1",
        "rationale": "【正常建图】测试幂等重放与片段引用拆分后再编辑",
        "serves": "exploration",
        "proposed_objects": [
            span_item(&fx, "sp.1", q1),
            {
                "local_ref": "u.1",
                "kind": "source_unit",
                "op": "create",
                "payload": {
                    "kind": "definition",
                    "display_title": "定义 1.1",
                    "parent": null,
                    "source_spans": ["$new:sp.1"],
                    "completeness": "complete"
                }
            },
            {
                "local_ref": "ds.1",
                "kind": "dialect_scope",
                "op": "create",
                "payload": {
                    "label": "域 1",
                    "anchor_unit": "$new:u.1",
                    "applies_to": "anchor_subtree",
                    "conventions": [{
                        "key": "sequence_index_origin",
                        "subject": "a_n",
                        "value": 0,
                        "text": "数列从 0 开始计数",
                        "evidence_spans": ["$new:sp.1"]
                    }],
                    "local_symbols": [{
                        "symbol_id": "sym_a",
                        "symbol": "a_n",
                        "role": "variable",
                        "meaning": "第 n 项"
                    }]
                }
            },
            {
                "local_ref": "ex.1",
                "kind": "expression_candidate",
                "op": "create",
                "payload": {
                    "surface_latex": "a_n = 2^n",
                    "dialect_scope": "$new:ds.1",
                    "symbol_refs": ["$new:ds.1#sym/sym_a"],
                    "candidate_status": "parsed",
                    "plain_note": "初始表达说明"
                }
            }
        ]
    });

    // 1. Exact idempotent replay returns identical change_set_id / version / fingerprint.
    let first = propose(&fx, body.clone());
    assert_eq!(first["status"], "staged", "{first}");
    let replay = propose(&fx, body.clone());
    assert_eq!(replay["change_set_id"], first["change_set_id"]);
    assert_eq!(replay["version"], first["version"]);
    assert_eq!(
        replay["proposal_fingerprint"],
        first["proposal_fingerprint"]
    );

    // Mutating payload under the same request_id is rejected as a conflict!
    let mut mutated = body.clone();
    mutated["rationale"] = json!("篡改同 request_id 载荷");
    let (_, is_err) = call_mcp(&fx, "propose_changes", mutated);
    assert!(
        is_err,
        "same request_id with different body must be rejected"
    );

    let cs_id = first["change_set_id"].as_str().unwrap().to_owned();
    let ds_id = staged_id(&first, "ds.1");
    let ex_id = staged_id(&first, "ex.1");

    // 2. Partial accept `ds.1` (pulling in `u.1`) -> splits `ex.1` into v2 (`system:split`)
    //    AND rewrites `$new:ds.1#sym/sym_a` to `<ds_id>#sym/sym_a`!
    let plan = plan_items(&fx.root, INV, sel(&first), vec!["ds.1".into()]).unwrap();
    assert!(plan.will_split);
    assert_eq!(plan.remaining_refs, vec!["ex.1"]);
    let acc1 = accept_items(
        &fx.root,
        INV,
        sel(&first),
        plan.selected_refs,
        plan.base_commit,
        plan.plan_fingerprint,
    )
    .unwrap();
    assert_eq!(acc1.split_version, Some(2));

    let q_v2 = list_queue(&fx.root, INV, Default::default()).unwrap();
    let v2 = q_v2
        .items
        .iter()
        .find(|i| i.change_set_id == cs_id && i.version == 2)
        .unwrap();
    assert_eq!(v2.proposed_by, "system:split");
    let rewritten_sym = &v2.proposal["proposed_objects"][0]["payload"]["symbol_refs"][0];
    assert_eq!(rewritten_sym, &json!(format!("{ds_id}#sym/sym_a")));

    // 3. R4 user amendment on the split v2 (`ex.1.plain_note`) -> v3 (`user:amend`) -> accept!
    let mut edited_ex = v2.proposal["proposed_objects"][0].clone();
    edited_ex["payload"]["plain_note"] = json!("用户修订后的表达式说明");
    let amend_v3 = amend_item(
        &fx.root,
        INV,
        ChangeSetSelection {
            change_set_id: cs_id.clone(),
            version: 2,
            proposal_fingerprint: v2.proposal_fingerprint.clone(),
        },
        "ex.1".into(),
        edited_ex,
        Some("补充说明".into()),
    )
    .unwrap();
    assert_eq!(amend_v3.version, 3);

    let v3_sel = ChangeSetSelection {
        change_set_id: cs_id.clone(),
        version: 3,
        proposal_fingerprint: amend_v3.proposal_fingerprint.clone(),
    };
    let v3_plan = plan_batch(&fx.root, INV, vec![v3_sel.clone()]).unwrap();
    // Stale OCC conflict check: passing wrong base_commit MUST fail and leave v3 staged!
    let occ_err = accept_batch(
        &fx.root,
        INV,
        v3_plan.selections.clone(),
        Some("sha256:0000000000000000000000000000000000000000000000000000000000000000".into()),
        v3_plan.batch_plan_fingerprint.clone(),
    );
    assert!(occ_err.is_err(), "stale base_commit must fail OCC");

    // Genuine accept succeeds.
    accept_batch(
        &fx.root,
        INV,
        v3_plan.selections,
        v3_plan.base_commit,
        v3_plan.batch_plan_fingerprint,
    )
    .unwrap();

    // 4. D18 soft warning when Agent tries to overwrite user-amended `plain_note` on accepted `ex.1`.
    let store = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    let snap = store.map_edit_snapshot().unwrap();
    let ex_rev = snap
        .objects
        .iter()
        .find(|o| o.object_id == ex_id)
        .unwrap()
        .revision
        .clone();
    let d18_res = propose(
        &fx,
        json!({
            "request_id": "e5-gov-d18-revert",
            "rationale": "【正常建图】尝试覆写用户修改过的说明",
            "serves": "exploration",
            "proposed_objects": [{
                "local_ref": "ed.ex",
                "kind": "expression_candidate",
                "op": "edit",
                "target_id": ex_id,
                "expected_revision": ex_rev,
                "changes": { "plain_note": { "action": "set", "value": "改回旧说明" } }
            }]
        }),
    );
    assert_eq!(d18_res["status"], "staged", "{d18_res}");
    assert!(
        has_diag(&d18_res, "warn", "overrides_user_amendment"),
        "expected D18 overrides_user_amendment warning: {d18_res}"
    );

    // 5. Legacy pre-R4 decision compatibility:
    //    (a) a historical `change_set_decisions` row with pre-R4 receipt (has `objects`, no
    //        `object_provenance`/`decision_mode`) returns fallback `accepted_as_proposed`;
    //    (b) a row with `receipt_json = NULL` opens and queries cleanly without error.
    let conn = rusqlite::Connection::open(fx.root.join("mathscape.sqlite3")).unwrap();
    let legacy_receipt = json!({ "objects": [{ "object_id": ds_id }] }).to_string();
    conn.execute(
        "UPDATE change_set_decisions SET receipt_json = ?1, batch_id = NULL WHERE change_set_id = ?2 AND version = 1",
        rusqlite::params![legacy_receipt, cs_id],
    )
    .unwrap();
    drop(conn);

    let reopened = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    let legacy_own = reopened
        .map_object_ownership(&ds_id)
        .unwrap()
        .expect("fallback ownership for legacy pre-R4 receipt row");
    assert_eq!(legacy_own.decision_mode, "accepted_as_proposed");

    let conn2 = rusqlite::Connection::open(fx.root.join("mathscape.sqlite3")).unwrap();
    conn2
        .execute(
            "UPDATE change_set_decisions SET receipt_json = NULL WHERE change_set_id = ?1 AND version = 1",
            [&cs_id],
        )
        .unwrap();
    drop(conn2);

    let reopened2 = SqliteArtifactStore::open(&fx.root.join("mathscape.sqlite3")).unwrap();
    assert!(reopened2.map_object_ownership(&ds_id).unwrap().is_none());
    let state_dir = fx.root.join("e5-state");
    let note = crate::review_delta::build_note(&reopened2, INV, &state_dir, "d1");
    assert!(
        note.is_some(),
        "review_delta must handle legacy NULL receipt rows cleanly"
    );
}
