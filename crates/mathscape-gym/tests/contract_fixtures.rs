use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use mathscape_gym::{
    APPROVED_PRODUCT_DEFAULTS, AnswerSpecView, AnswerState, BlockId, ContentHash, DomainInput,
    DomainTask, ExactRational, ExposureKind, GateACheck, GateARecord, GateBEvidenceChecklist,
    GateBRecord, GateDecisionState, GymCommandError, GymContractError, GymErrorChannel,
    GymErrorCode, GymPlayView, GymRevealKind, GymRevealResponse, GymRunEvent, GymRunState,
    GymSubmitAnswerRequest, HelloResult, ItemId, ItemPlayState, ItemVerificationState,
    JsonRpcErrorResponse, JsonRpcRequest, JsonRpcResponse, JsonRpcSuccessResponse, JudgeResult,
    PINNED_CORE_SHA256, PINNED_SCHEMA_SHA256, PINNED_VERIFIER_SHA256, PacketHandle, PacketId,
    Pinned, PlayControl, PlayControlState, PlayId, ReaderItemView, RenderOp, RequestId,
    RevealDecision, ReviewManifest, RunId, SampleParams, SampleResult, SeedU64, SubmitInkRef,
    TeacherPacket, UnlockBlockSpec, VerificationResult, VerificationStatus, VerifyResult,
    VerifyVerdict, VisibleBlock, canonical_json_sha256, classify_rpc_error, evaluate_reveal,
    parse_strict_json, pinned_release, reject_code_keys, reject_floats, sha256_raw_bytes,
    validate_gate_b_promotion, validate_reader_packet_hygiene, validate_review_manifest,
    validate_unlock_graph, verify_core_tree, verify_embedded_pins, verify_packet_pair_binding,
};
use serde_json::{Value, json};

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    crate_root()
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn fixtures_dir() -> PathBuf {
    repo_root().join("fixtures").join("gym")
}

fn read_fixture_value(name: &str) -> (Vec<u8>, Value) {
    let path = fixtures_dir().join(name);
    let raw = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let val = parse_strict_json(&raw).unwrap_or_else(|e| panic!("strict json {name}: {e}"));
    (raw, val)
}

#[test]
fn test_embedded_pins_and_vendored_core_tree_integrity() {
    let manifest = verify_embedded_pins().expect("embedded pins verify cleanly");
    let synth_dir = crate_root()
        .join("vendor")
        .join("gym-core")
        .join("synthesis");
    verify_core_tree(&synth_dir, &manifest).expect("vendored 62-file core tree verifies cleanly");

    // Negative check 1: 1-byte tamper in a temp copy must fail.
    let tmp = std::env::temp_dir().join(format!("mathscape-gym-tamper-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    copy_dir_recursive(&synth_dir, &tmp).expect("copy temp core");

    let target = tmp.join("gym").join("worker.py");
    let mut bytes = fs::read(&target).expect("read worker.py");
    bytes.push(b'\n');
    fs::write(&target, &bytes).expect("tamper worker.py");
    let err = verify_core_tree(&tmp, &manifest).expect_err("tampered file must fail");
    assert!(matches!(err, GymContractError::CoreTreeIntegrity(_)));

    // Restore worker.py, then add an unlisted extra file -> must fail.
    fs::copy(synth_dir.join("gym").join("worker.py"), &target).expect("restore worker.py");
    fs::write(tmp.join("unlisted.py"), b"# extra\n").expect("write extra");
    let err = verify_core_tree(&tmp, &manifest).expect_err("unlisted extra file must fail");
    assert!(matches!(err, GymContractError::CoreTreeIntegrity(_)));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_fixtures_index_raw_byte_digests_and_byte_vectors() {
    let (index_raw, index_val) = read_fixture_value("index.json");
    let pinned_index = Pinned::<Value>::from_raw_json(index_raw).expect("pin index.json");
    assert_eq!(pinned_index.decoded["protocol"], "gym/1");
    assert_eq!(pinned_index.decoded["core_sha256"], PINNED_CORE_SHA256);
    assert_eq!(
        pinned_index.decoded["verifier_sha256"],
        PINNED_VERIFIER_SHA256
    );
    assert_eq!(pinned_index.decoded["schema_sha256"], PINNED_SCHEMA_SHA256);

    let fixtures = index_val["fixtures"].as_array().expect("fixtures array");
    assert_eq!(fixtures.len(), 10);

    for item in fixtures {
        let fname = item["file"].as_str().expect("file name");
        let expected_bytes = item["bytes"].as_u64().expect("bytes") as usize;
        let expected_sha = ContentHash::parse(item["sha256"].as_str().expect("sha256"))
            .expect("valid expected sha256");

        let raw = fs::read(fixtures_dir().join(fname)).expect("read fixture");
        assert_eq!(raw.len(), expected_bytes, "byte len mismatch for {fname}");
        let pinned = Pinned::<Value>::from_raw_json(raw).expect("strict parse fixture");
        pinned
            .verify_digest(&expected_sha)
            .unwrap_or_else(|e| panic!("raw digest mismatch for {fname}: {e}"));
    }

    // Verify exact raw-byte LF vs CRLF vectors (NO normalization) and canonical u64 + CJK vector.
    let vectors = &index_val["byte_digest_vectors"];
    let lf_text = vectors["utf8_lf"]["text"].as_str().unwrap();
    let crlf_text = vectors["utf8_crlf"]["text"].as_str().unwrap();
    let lf_sha = sha256_raw_bytes(lf_text.as_bytes());
    let crlf_sha = sha256_raw_bytes(crlf_text.as_bytes());
    assert_eq!(
        lf_sha.as_str(),
        vectors["utf8_lf"]["sha256"].as_str().unwrap()
    );
    assert_eq!(
        crlf_sha.as_str(),
        vectors["utf8_crlf"]["sha256"].as_str().unwrap()
    );
    assert_ne!(lf_sha, crlf_sha);

    let canon_obj = &vectors["canonical_u64_boundary"]["object"];
    let canon_sha = canonical_json_sha256(canon_obj).expect("canonical digest");
    assert_eq!(
        canon_sha.as_str(),
        vectors["canonical_u64_boundary"]["canonical_sha256"]
            .as_str()
            .unwrap()
    );
    // Ensure u64::MAX parses strictly without precision loss.
    let seed_max = SeedU64::parse_decimal_str(canon_obj["seed"].as_str().unwrap()).unwrap();
    assert_eq!(seed_max.get(), u64::MAX);
}

#[test]
fn test_f1_hello_handshake_and_missing_capability() {
    let (_raw, val) = read_fixture_value("f1_hello.json");
    let exchanges = val["exchanges"].as_array().expect("exchanges");
    assert_eq!(exchanges.len(), 2);

    // Exchange 1: normal handshake.
    let req1: JsonRpcRequest = serde_json::from_value(exchanges[0]["request"].clone()).unwrap();
    assert_eq!(req1.jsonrpc, "2.0");
    let resp1: JsonRpcResponse<HelloResult> =
        serde_json::from_value(exchanges[0]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: hello, .. }) = resp1 else {
        panic!("expected hello success");
    };
    let pin = pinned_release();
    assert_eq!(hello.protocol, pin.protocol);
    assert_eq!(hello.protocol_major, pin.protocol_major);
    assert_eq!(hello.runtime.core_sha256, pin.core_sha256);
    assert_eq!(hello.runtime.verifier_sha256, pin.verifier_sha256);
    assert_eq!(hello.runtime.schema_sha256, pin.schema_sha256);
    assert_eq!(hello.domains.len(), 6);
    assert_eq!(hello.generators.len(), 7);

    let domain_tasks: BTreeSet<DomainTask> = hello.domains.iter().map(|d| d.task).collect();
    for task in DomainTask::ALL {
        assert!(domain_tasks.contains(&task), "missing domain {task}");
    }

    // Exchange 2: missing capability -> -32002 error on CapabilityOrVersionMismatch channel.
    let resp2: JsonRpcResponse<HelloResult> =
        serde_json::from_value(exchanges[1]["response"].clone()).unwrap();
    let JsonRpcResponse::Error(JsonRpcErrorResponse { error, .. }) = resp2 else {
        panic!("expected capability error");
    };
    assert_eq!(error.code, -32002);
    assert_eq!(
        classify_rpc_error(error.code, &error.data.reason_code),
        GymErrorChannel::CapabilityOrVersionMismatch
    );
}

#[test]
fn test_f2_linear_twin_and_product_default_1_unlock() {
    let (_raw, val) = read_fixture_value("f2_linear_twin.json");

    let sample_resp: JsonRpcResponse<SampleResult> =
        serde_json::from_value(val["sample_exchange"]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: batch, .. }) = sample_resp else {
        panic!("expected sample batch");
    };
    assert!(!batch.groups.is_empty());
    assert_eq!(batch.groups[0].domain_task, DomainTask::LinearObservationV1);

    let judge_resp: JsonRpcResponse<JudgeResult> =
        serde_json::from_value(val["single_item_judge_exchange"]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: judge, .. }) = judge_resp else {
        panic!("expected judge result");
    };
    assert_eq!(judge.status, VerificationStatus::Verified);

    let gate_a: GateACheck = serde_json::from_value(val["gate_a"].clone()).unwrap();
    assert!(gate_a.passed);
    assert!(gate_a.failures.is_empty());

    let teacher: TeacherPacket = serde_json::from_value(val["teacher_packet"].clone()).unwrap();
    let reader = verify_packet_pair_binding(&val["reader_packet"], &teacher)
        .expect("F2 reader/teacher binding valid");
    assert_eq!(reader.items.len(), 2);

    // Exercise Product Default #1 unlock semantics on the F2 twin.
    let pack_items: Vec<ItemId> = reader
        .items
        .iter()
        .map(|i| ItemId::parse(i.item_id.clone()).unwrap())
        .collect();
    let blocks = UnlockBlockSpec::from_wire_dependencies(&reader.unlock_dependencies).unwrap();
    validate_unlock_graph(&pack_items, &blocks).expect("F2 unlock graph is a valid DAG");

    let item0 = pack_items[0].clone();
    let item1 = pack_items[1].clone();
    let fb0 = BlockId::parse(format!("item_feedback:{item0}")).unwrap();
    let fb1 = BlockId::parse(format!("item_feedback:{item1}")).unwrap();
    let hint1_1 = BlockId::parse(format!("item_hint:{item1}:1")).unwrap();
    let hint1_2 = BlockId::parse(format!("item_hint:{item1}:2")).unwrap();
    let hint1_5 = BlockId::parse(format!("item_hint:{item1}:5")).unwrap();
    let stage1 = BlockId::parse("stage_1").unwrap();
    let stage2 = BlockId::parse("stage_2").unwrap();

    let mut states: BTreeMap<ItemId, ItemPlayState> = BTreeMap::new();
    let mut revealed: BTreeSet<BlockId> = BTreeSet::new();

    // Progressive hints on unanswered item1: level 2 locked until level 1 revealed;
    // levels 1..4 unlock cleanly without exposure, level 5 (marks_exposed) asks early confirm.
    assert!(matches!(
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &hint1_2, false).unwrap(),
        RevealDecision::Locked { ref missing_blocks, .. } if missing_blocks == &vec![hint1_1.clone()]
    ));
    for lvl in 1..=4u8 {
        let bid = BlockId::parse(format!("item_hint:{item1}:{lvl}")).unwrap();
        let dec = evaluate_reveal(&pack_items, &blocks, &states, &revealed, &bid, false).unwrap();
        assert!(matches!(
            dec,
            RevealDecision::Allowed { ref exposures_to_record, .. } if exposures_to_record.is_empty()
        ));
        revealed.insert(bid);
    }
    assert!(matches!(
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &hint1_5, false).unwrap(),
        RevealDecision::NeedsEarlyConfirmation { ref unsubmitted_items, .. } if unsubmitted_items == &vec![item1.clone()]
    ));

    // Before submitting anything: single-item feedback locked; stage_1 asks early confirmation.
    assert!(matches!(
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &fb0, false).unwrap(),
        RevealDecision::Locked { .. }
    ));

    // Submit item0 ONLY: item0 feedback allowed (0 exposures), sibling item1 feedback still locked!
    states.insert(
        item0.clone(),
        ItemPlayState {
            answer: AnswerState::Submitted,
            hint_max: None,
            review_max: 0,
            verification: ItemVerificationState::Verified,
        },
    );
    let d_fb0 = evaluate_reveal(&pack_items, &blocks, &states, &revealed, &fb0, false).unwrap();
    assert!(matches!(
        d_fb0,
        RevealDecision::Allowed { ref exposures_to_record, .. } if exposures_to_record.is_empty()
    ));
    let d_fb1 = evaluate_reveal(&pack_items, &blocks, &states, &revealed, &fb1, true).unwrap();
    assert!(
        matches!(d_fb1, RevealDecision::Locked { ref missing_submitted, .. } if missing_submitted == &vec![item1.clone()]),
        "single-item feedback must never unlock for unsubmitted sibling even if confirm_early=true"
    );

    // Request stage_1 while item1 is unanswered -> NeedsEarlyConfirmation listing item1.
    let d_s1_ask =
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &stage1, false).unwrap();
    assert!(matches!(
        d_s1_ask,
        RevealDecision::NeedsEarlyConfirmation { ref unsubmitted_items, .. }
            if unsubmitted_items == &vec![item1.clone()]
    ));

    // Confirm early on stage_1 -> Allowed AND emits atomic EarlyReveal exposure for item1.
    let d_s1_ok = evaluate_reveal(&pack_items, &blocks, &states, &revealed, &stage1, true).unwrap();
    match d_s1_ok {
        RevealDecision::Allowed {
            exposures_to_record,
            ..
        } => {
            assert_eq!(exposures_to_record.len(), 1);
            assert_eq!(exposures_to_record[0].item_id, item1);
            assert_eq!(exposures_to_record[0].kind, ExposureKind::EarlyReveal);
        }
        other => panic!("expected Allowed with early exposure, got {other:?}"),
    }

    // stage_2 stays locked until stage_1 is recorded in revealed_blocks.
    assert!(matches!(
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &stage2, true).unwrap(),
        RevealDecision::Locked { ref missing_blocks, .. } if missing_blocks == &vec![stage1.clone()]
    ));
    revealed.insert(stage1);
    assert!(matches!(
        evaluate_reveal(&pack_items, &blocks, &states, &revealed, &stage2, true).unwrap(),
        RevealDecision::Allowed { .. }
    ));
}

#[test]
fn test_f3_inequality_d06_shift2_vs_shift3_and_strict_gap() {
    let (_raw, val) = read_fixture_value("f3_inequality_d06.json");

    for key in ["shift_2", "shift_3"] {
        let sub = &val[key];
        let gate_a: GateACheck = serde_json::from_value(sub["gate_a"].clone()).unwrap();
        assert!(gate_a.passed, "{key} gate_a failed: {:?}", gate_a.failures);
        let teacher: TeacherPacket = serde_json::from_value(sub["teacher_packet"].clone()).unwrap();
        let reader = verify_packet_pair_binding(&sub["reader_packet"], &teacher)
            .unwrap_or_else(|e| panic!("{key} packet pair failed: {e}"));
        assert_eq!(reader.domain_task, DomainTask::InequalityTightnessV1);
    }

    for key in ["d06_relaxation_shift_2", "d06_relaxation_shift_3"] {
        let v_resp: JsonRpcResponse<VerifyResult> =
            serde_json::from_value(val[key]["verify_exchange"]["response"].clone()).unwrap();
        let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: vr, .. }) = v_resp else {
            panic!("{key} verify expected success");
        };
        vr.validate_invariants().unwrap();
        assert_eq!(vr.verdict, VerifyVerdict::Accepted);

        let r_resp: JsonRpcResponse<ReviewManifest> =
            serde_json::from_value(val[key]["review_exchange"]["response"].clone()).unwrap();
        let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: rev, .. }) = r_resp else {
            panic!("{key} review expected success");
        };
        validate_review_manifest(&rev).unwrap();
    }

    let sg_resp: JsonRpcResponse<VerificationResult> =
        serde_json::from_value(val["strict_gap_valid_exchange"]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: sg, .. }) = sg_resp else {
        panic!("expected strict_gap_valid success");
    };
    assert_eq!(sg.status, VerificationStatus::Verified);
}

#[test]
fn test_f4_unknown_never_coerced_and_self_supplied_witness() {
    let (_raw, val) = read_fixture_value("f4_unknown_result.json");
    let exchanges = val["exchanges"].as_array().unwrap();
    assert_eq!(exchanges.len(), 4);

    // 1. gym.solve -> unknown
    let r0: JsonRpcResponse<VerificationResult> =
        serde_json::from_value(exchanges[0]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse {
        result: solve_res, ..
    }) = r0
    else {
        panic!("expected solve unknown");
    };
    assert_eq!(solve_res.status, VerificationStatus::Unknown);

    // 2. gym.verify with valid self-supplied witness -> accepted, disproves_proposition == false
    let r1: JsonRpcResponse<VerifyResult> =
        serde_json::from_value(exchanges[1]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: ok_ver, .. }) = r1 else {
        panic!("expected verify accepted");
    };
    ok_ver.validate_invariants().unwrap();
    assert_eq!(ok_ver.verdict, VerifyVerdict::Accepted);

    // 3. gym.verify with bad witness -> rejected, disproves_proposition == false
    let r2: JsonRpcResponse<VerifyResult> =
        serde_json::from_value(exchanges[2]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse {
        result: mut bad_ver,
        ..
    }) = r2
    else {
        panic!("expected verify rejected");
    };
    bad_ver.validate_invariants().unwrap();
    assert_eq!(bad_ver.verdict, VerifyVerdict::Rejected);
    assert!(!bad_ver.disproves_proposition);

    // Invariant guard rejects disproves_proposition = true.
    bad_ver.disproves_proposition = true;
    assert!(bad_ver.validate_invariants().is_err());

    // 4. gym.judge grades via self-supplied witness even when default solve is unknown
    let r3: JsonRpcResponse<JudgeResult> =
        serde_json::from_value(exchanges[3]["response"].clone()).unwrap();
    let JsonRpcResponse::Success(JsonRpcSuccessResponse { result: judge, .. }) = r3 else {
        panic!("expected judge success");
    };
    assert_eq!(judge.status, VerificationStatus::Verified);
    assert_eq!(judge.solved.status, VerificationStatus::Unknown);
}

#[test]
fn test_f5_protocol_error_matrix_and_recovery_channels() {
    let (_raw, val) = read_fixture_value("f5_protocol_errors.json");
    let cases = val["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 15);

    let mut restart_count = 0usize;
    let mut recoverable_count = 0usize;
    let mut cap_mismatch_count = 0usize;
    let mut domain_channel_count = 0usize;

    for case in cases {
        let resp: JsonRpcResponse<VerificationResult> =
            serde_json::from_value(case["response"].clone()).unwrap();
        match resp {
            JsonRpcResponse::Error(err_resp) => {
                match classify_rpc_error(err_resp.error.code, &err_resp.error.data.reason_code) {
                    GymErrorChannel::ProtocolRestartWorker => restart_count += 1,
                    GymErrorChannel::ProtocolRecoverable => recoverable_count += 1,
                    GymErrorChannel::CapabilityOrVersionMismatch => cap_mismatch_count += 1,
                    other => panic!("unexpected channel {other:?}"),
                }
            }
            JsonRpcResponse::Success(ok_resp) => {
                assert!(matches!(
                    ok_resp.result.status,
                    VerificationStatus::InvalidInput | VerificationStatus::Unsupported
                ));
                domain_channel_count += 1;
            }
        }
    }

    assert_eq!(restart_count, 3); // invalid_utf8 + request_frame_too_large + response_frame_too_large
    assert_eq!(cap_mismatch_count, 1); // unsupported_protocol_major
    assert_eq!(recoverable_count, 9);
    assert_eq!(domain_channel_count, 2); // invalid_input + unsupported
}

#[test]
fn test_f6_five_stage_review_and_tamper_rejections() {
    let (_raw, val) = read_fixture_value("f6_review_5step.json");
    let gate_a: GateACheck = serde_json::from_value(val["gate_a"].clone()).unwrap();
    assert!(gate_a.passed);

    let teacher: TeacherPacket = serde_json::from_value(val["teacher_packet"].clone()).unwrap();
    let reader = verify_packet_pair_binding(&val["reader_packet"], &teacher)
        .expect("F6 3-item triad binding valid");
    assert_eq!(reader.items.len(), 3);
    assert!(reader.experimental);

    // 1-byte mutation in reader_packet -> rejected by binding check.
    let mut tampered_reader = val["reader_packet"].clone();
    tampered_reader["group_id"] = Value::String("tampered-group".to_owned());
    let err = verify_packet_pair_binding(&tampered_reader, &teacher).unwrap_err();
    assert!(matches!(
        err,
        GymContractError::PinMismatch {
            field: "reader_canonical_sha256",
            ..
        }
    ));

    // Spoiler key injected in reader_packet -> rejected by hygiene validator.
    let mut leaky_reader = val["reader_packet"].clone();
    leaky_reader["hints"] = json!(["secret"]);
    let err = validate_reader_packet_hygiene(&leaky_reader).unwrap_err();
    assert!(matches!(err, GymContractError::SpoilerKeyForbidden(_)));

    // Jargon injected in stage 2 -> rejected by pre-stage-4 anti-jargon gate.
    let mut jargon_review = teacher.review.clone();
    jargon_review.stages[1]
        .text
        .push_str(" 这里用了 Farkas 引理");
    let err = validate_review_manifest(&jargon_review).unwrap_err();
    assert!(matches!(
        err,
        GymContractError::PreStage4JargonForbidden { stage: 2, .. }
    ));

    // Broken fact_id reference -> rejected.
    let mut bad_fact_review = teacher.review.clone();
    bad_fact_review.stages[0]
        .fact_ids
        .push("nonexistent_fact_id".to_owned());
    assert!(validate_review_manifest(&bad_fact_review).is_err());
}

#[test]
fn test_extra_four_domains_full_six_domain_coverage() {
    let mut seen_domains: BTreeSet<DomainTask> = BTreeSet::new();

    // Linear & Inequality from F2/F3
    for fname in ["f2_linear_twin.json", "f3_inequality_d06.json"] {
        let (_raw, val) = read_fixture_value(fname);
        let rp = if fname.contains("f3") {
            &val["shift_2"]["reader_packet"]
        } else {
            &val["reader_packet"]
        };
        let r = validate_reader_packet_hygiene(rp).unwrap();
        seen_domains.insert(r.domain_task);
    }

    // Affine, Time, Matrix
    for fname in [
        "extra_affine_packet.json",
        "extra_time_packet.json",
        "extra_matrix_packet.json",
    ] {
        let (_raw, val) = read_fixture_value(fname);
        let gate_a: GateACheck = serde_json::from_value(val["gate_a"].clone()).unwrap();
        assert!(gate_a.passed, "{fname} gate_a failed");
        let teacher: TeacherPacket = serde_json::from_value(val["teacher_packet"].clone()).unwrap();
        let reader = verify_packet_pair_binding(&val["reader_packet"], &teacher)
            .unwrap_or_else(|e| panic!("{fname} pair failed: {e}"));
        let pack_items: Vec<ItemId> = reader
            .items
            .iter()
            .map(|i| ItemId::parse(i.item_id.clone()).unwrap())
            .collect();
        let blocks = UnlockBlockSpec::from_wire_dependencies(&reader.unlock_dependencies).unwrap();
        validate_unlock_graph(&pack_items, &blocks).unwrap();
        seen_domains.insert(reader.domain_task);

        // Confirm DomainInput roundtrips cleanly through JSON.
        for item in &reader.items {
            let roundtrip: DomainInput =
                serde_json::from_value(serde_json::to_value(&item.public).unwrap()).unwrap();
            assert_eq!(roundtrip, item.public);
            assert_eq!(item.public.field(), "Q");
        }
    }

    // Duality (both flow network with cap=9 AND quant arbitrage)
    let (_raw, duality_val) = read_fixture_value("extra_duality_packet.json");
    for skin_key in ["flow_network_cap_9", "quant_arbitrage"] {
        let sub = &duality_val[skin_key];
        let gate_a: GateACheck = serde_json::from_value(sub["gate_a"].clone()).unwrap();
        assert!(gate_a.passed, "{skin_key} gate_a failed");
        let teacher: TeacherPacket = serde_json::from_value(sub["teacher_packet"].clone()).unwrap();
        let reader = verify_packet_pair_binding(&sub["reader_packet"], &teacher).unwrap();
        seen_domains.insert(reader.domain_task);
    }

    assert_eq!(seen_domains.len(), 6);
    for task in DomainTask::ALL {
        assert!(seen_domains.contains(&task), "domain not covered: {task}");
    }
}

#[test]
fn test_scalar_strictness_and_code_key_guards() {
    // Duplicate keys rejected at any nesting level.
    let dup = br#"{"a": 1, "b": {"x": 1, "x": 2}}"#;
    assert!(matches!(
        parse_strict_json(dup),
        Err(GymContractError::DuplicateJsonKey(k)) if k == "x"
    ));

    // Floating-point numbers rejected in exact mathematical payloads.
    let with_float = json!({"A": [[1, 2.5]]});
    assert!(matches!(
        reject_floats(&with_float, "$"),
        Err(GymContractError::FloatForbidden(_))
    ));

    // Seeds strictly u64 decimal without overflow or leading zero.
    assert_eq!(SeedU64::parse_decimal_str("0").unwrap().get(), 0);
    assert_eq!(
        SeedU64::parse_decimal_str("18446744073709551615")
            .unwrap()
            .get(),
        u64::MAX
    );
    assert!(SeedU64::parse_decimal_str("18446744073709551616").is_err());
    assert!(SeedU64::parse_decimal_str("01").is_err());
    assert!(SeedU64::parse_decimal_str("-1").is_err());
    assert!(SeedU64::parse_decimal_str("+1").is_err());
    // Seed serializes strictly as decimal string (never JS Number!).
    assert_eq!(
        serde_json::to_string(&SeedU64::new(u64::MAX)).unwrap(),
        "\"18446744073709551615\""
    );

    // ExactRational strictness.
    assert_eq!(ExactRational::parse("0").unwrap().as_str(), "0");
    assert_eq!(ExactRational::parse("-5/7").unwrap().as_str(), "-5/7");
    assert_eq!(ExactRational::from_ratio(6, -9).unwrap().as_str(), "-2/3");
    assert!(ExactRational::parse("2/4").is_err());
    assert!(ExactRational::parse("3/1").is_err());
    assert!(ExactRational::parse("1/0").is_err());
    assert!(ExactRational::parse("-0").is_err());
    assert!(ExactRational::parse("1.5").is_err());

    // Code injection keys rejected, while `lambda` (eigenvalue in time_observation/v1) allowed.
    let mut bad_params = BTreeMap::new();
    bad_params.insert("python_code".to_owned(), json!("import os"));
    let sp = SampleParams {
        generator_ref: "builtin:linear_observation/twin@1".to_owned(),
        params: Some(bad_params),
        seed: SeedU64::new(42),
        start: None,
        count: None,
        limits: None,
    };
    assert!(matches!(
        sp.validate_no_code_injection(),
        Err(GymContractError::CodeKeyForbidden(_))
    ));
    let eigen = json!({"lambda": "2/3", "action": "eigen"});
    reject_code_keys(&eigen, "$").expect("lambda is legitimately allowed for eigenvalues");
}

#[test]
fn test_desktop_dtos_product_defaults_and_gate_b_rules() {
    // Verify approved product defaults match proposal.md §01 at compile time.
    const {
        assert!(APPROVED_PRODUCT_DEFAULTS.single_item_feedback_independent_only);
        assert!(APPROVED_PRODUCT_DEFAULTS.allow_explicit_early_reveal_with_exposure);
        assert!(!APPROVED_PRODUCT_DEFAULTS.research_auto_wake_model_default);
        assert!(!APPROVED_PRODUCT_DEFAULTS.dynamic_isolation_default_enabled);
    }

    // Closed Desktop DTO roundtrip check.
    let view = GymPlayView {
        play_id: PlayId::parse("play_01").unwrap(),
        packet_handle: PacketHandle::parse("pkt_handle_01").unwrap(),
        rev: 3,
        domain_task: DomainTask::AffineOrbitV1,
        title: "Affine contrast".to_owned(),
        experimental: false,
        items: vec![ReaderItemView {
            item_id: ItemId::parse("item_0").unwrap(),
            prompt_title: "Item A".to_owned(),
            statement: "Compute x_5".to_owned(),
            public: DomainInput::Affine(mathscape_gym::AffineOrbitPublic {
                field: "Q".to_owned(),
                l: 2,
                m: 1,
                b: 3,
                initial: 5,
                n: 5,
            }),
            answer_spec: AnswerSpecView {
                kind: "exact_rational".to_owned(),
                choices: vec![],
                accepts_rational_value: true,
                accepts_ink_submission: true,
            },
            hint_count: 5,
            state: ItemPlayState::default(),
            latest_prediction: None,
            latest_ink_ref: None,
        }],
        revealed_blocks: vec![VisibleBlock {
            block_id: BlockId::parse("stage_1").unwrap(),
            kind: GymRevealKind::ReviewStage,
            level: Some(1),
            affected_item_ids: vec![ItemId::parse("item_0").unwrap()],
            title: Some("Step 1".to_owned()),
            text: Some("Observation".to_owned()),
            ops: vec![RenderOp::Advance {
                stage_index: 1,
                label_key: "gym.review.stage1".to_owned(),
            }],
        }],
        controls: vec![PlayControl {
            block_id: BlockId::parse("stage_2").unwrap(),
            kind: GymRevealKind::ReviewStage,
            item_id: None,
            level: Some(2),
            state: PlayControlState::Locked,
            affected_item_ids: vec![ItemId::parse("item_0").unwrap()],
        }],
        prior_exposure: vec![],
        closed_ms: None,
    };
    let encoded = serde_json::to_value(&view).unwrap();
    let decoded: GymPlayView = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, view);

    let submit_empty = GymSubmitAnswerRequest {
        play_id: PlayId::parse("play_01").unwrap(),
        item_id: ItemId::parse("item_0").unwrap(),
        expected_rev: 3,
        request_id: RequestId::parse("req_1").unwrap(),
        prediction: Some("   ".to_owned()),
        ink_ref: None,
    };
    assert!(!submit_empty.has_attempt());
    let submit_ink = GymSubmitAnswerRequest {
        ink_ref: Some(SubmitInkRef {
            document_id: "doc_1".to_owned(),
            page_id: "p1".to_owned(),
            captured_head_seq: 9,
            stroke_ids: vec!["s1".to_owned()],
        }),
        ..submit_empty
    };
    assert!(submit_ink.has_attempt());

    let reveal_resp = GymRevealResponse::NeedsConfirmation {
        rev: 3,
        block_id: BlockId::parse("stage_1").unwrap(),
        affected_item_ids: vec![ItemId::parse("item_0").unwrap()],
        unsubmitted_items: vec![ItemId::parse("item_0").unwrap()],
    };
    let reveal_roundtrip: GymRevealResponse =
        serde_json::from_value(serde_json::to_value(&reveal_resp).unwrap()).unwrap();
    assert_eq!(reveal_roundtrip, reveal_resp);

    let run_evt = GymRunEvent {
        instance_epoch: 1,
        run_id: RunId::parse("run_01").unwrap(),
        seq: 4,
        state: GymRunState::Running,
        attempted: 10,
        accepted: 2,
        reason_code: None,
    };
    let err_dto = GymCommandError {
        code: GymErrorCode::StaleView,
        retryable: true,
        request_id: Some(RequestId::parse("req_1").unwrap()),
    };
    assert_eq!(
        serde_json::from_value::<GymRunEvent>(serde_json::to_value(&run_evt).unwrap()).unwrap(),
        run_evt
    );
    assert_eq!(
        serde_json::from_value::<GymCommandError>(serde_json::to_value(&err_dto).unwrap()).unwrap(),
        err_dto
    );

    // Gate B promotion rules.
    let h1 = sha256_raw_bytes(b"reader_v1");
    let h_teacher = sha256_raw_bytes(b"teacher_v1");
    let h_unlock = sha256_raw_bytes(b"unlock_v1");
    let mut gate_a = GateARecord {
        receipt_id: "ga_1".to_owned(),
        packet_id: PacketId::parse("pkt_1").unwrap(),
        packet_rev: 1,
        reader_digest: h1.clone(),
        teacher_digest: h_teacher,
        unlock_policy_digest: h_unlock,
        verifier_sha256: ContentHash::parse(PINNED_VERIFIER_SHA256).unwrap(),
        core_sha256: ContentHash::parse(PINNED_CORE_SHA256).unwrap(),
        policy_version: mathscape_gym::GYM_POLICY_VERSION.to_owned(),
        state: GateDecisionState::Approved,
    };
    let mut gate_b = GateBRecord {
        family_id: mathscape_gym::FamilyId::parse("fam_1").unwrap(),
        family_rev: 1,
        decision_seq: 1,
        generator_ref: mathscape_gym::GeneratorRef::parse("builtin:linear_observation/twin@1")
            .unwrap(),
        generator_version: "1".to_owned(),
        member_reader_digests: vec![h1],
        gate_a_receipt_ids: vec!["ga_1".to_owned()],
        evidence: GateBEvidenceChecklist {
            has_counterexamples: true,
            has_held_out_structure: true,
            has_cross_session_handoff: true,
            has_delayed_user_transfer: true,
            has_human_review: true,
        },
        state: GateDecisionState::Approved,
    };
    validate_gate_b_promotion(&gate_b, std::slice::from_ref(&gate_a))
        .expect("complete Gate B promotion passes");

    // Revoking Gate A blocks Gate B promotion.
    gate_a.state = GateDecisionState::Revoked;
    assert!(validate_gate_b_promotion(&gate_b, std::slice::from_ref(&gate_a)).is_err());

    // Missing any of the 5 Gate B evidence checks blocks promotion.
    gate_a.state = GateDecisionState::Approved;
    gate_b.evidence.has_delayed_user_transfer = false;
    assert!(validate_gate_b_promotion(&gate_b, std::slice::from_ref(&gate_a)).is_err());
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}
