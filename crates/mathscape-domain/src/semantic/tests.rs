use super::*;
use serde_json::json;

fn actor() -> ActorRef {
    ActorRef::parse("agent:codex").unwrap()
}

#[test]
fn trust_axis_is_a_fixed_mapping() {
    use AlignmentReviewStatus as S;
    for (status, axis) in [
        (S::Unmatched, AlignmentStatus::Unmatched),
        (S::RetrievedCandidate, AlignmentStatus::Candidate),
        (S::ContextChecked, AlignmentStatus::Candidate),
        (S::PartiallyAligned, AlignmentStatus::Candidate),
        (S::Ambiguous, AlignmentStatus::Candidate),
        (S::SemanticallyReviewed, AlignmentStatus::Reviewed),
        (S::Accepted, AlignmentStatus::Accepted),
        (S::Disputed, AlignmentStatus::Disputed),
        (S::Incompatible, AlignmentStatus::Disputed),
    ] {
        assert_eq!(status.trust_axis(), axis, "{status:?}");
    }
    assert!(!S::Accepted.agent_writable());
    assert!(!S::SemanticallyReviewed.agent_writable());
    assert!(!S::FormallyRelated.user_reviewable());
    assert!(S::Accepted.user_reviewable());
}

#[test]
fn same_as_is_not_a_relation() {
    assert!(serde_json::from_value::<AlignmentRelation>(json!("same_as")).is_err());
    assert_eq!(
        serde_json::from_value::<AlignmentRelation>(json!("overlaps_with")).unwrap(),
        AlignmentRelation::OverlapsWith
    );
}

#[test]
fn agent_writes_at_most_claimed_paid() {
    assert!(DebtStatus::ClaimedPaid.agent_writable());
    for status in [DebtStatus::Paid, DebtStatus::Waived, DebtStatus::Obsolete] {
        assert!(!status.agent_writable());
    }
}

#[test]
fn stored_payloads_round_trip_in_the_source_envelope() {
    let draft: SemanticEntityDraft = serde_json::from_value(json!({
        "semantic_kind": "declaration",
        "home_theory": "mathscape:semantic-entity/t",
        "preferred_labels": [{ "lang": "zh", "label": "Cassini 恒等式" }],
        "conventions": [{ "key": "sequence_index_origin", "subject": "F", "value": 0,
                          "text": "F₀ = 0", "basis": "mathlib" }],
        "mathlib_baseline": { "decl": "Int.fib_succ_mul_fib_pred_sub_fib_sq",
                              "module": "Mathlib.Data.Int.Fib.Lemmas",
                              "relation_hint": "specializes", "status": "unchecked" },
        "declaration": { "declaration_kind": "theorem",
                         "binders": [{ "name": "n", "type": "ℕ", "role": "universal" }],
                         "statement": { "text": "$F_{n+1}F_{n-1}-F_n^2=(-1)^n$" } }
    }))
    .unwrap();
    let payload = SemanticPayload::SemanticEntity(SemanticEntity {
        draft,
        structural_completeness: None,
        promotion_status: None,
        trust: semantic_trust(AlignmentStatus::Unmatched, &actor()),
    });
    let value = serde_json::to_value(&payload).unwrap();
    assert_eq!(value["payload_kind"], "semantic_entity");
    assert_eq!(value["payload"]["semantic_kind"], "declaration");
    assert_eq!(value["payload"]["trust"]["alignment"], "unmatched");
    let back: SemanticPayload = serde_json::from_value(value).unwrap();
    assert_eq!(back, payload);
    assert_eq!(back.entity_kind(), EntityKind::SemanticEntity);
    assert_eq!(
        DomainPayload::Semantic(back).payload_shape(),
        PayloadShape::Entity
    );
}

#[test]
fn drafts_reject_server_fields_and_unknown_keys() {
    let base = json!({
        "semantic_kind": "concept",
        "home_theory": "mathscape:semantic-entity/t",
        "preferred_labels": [{ "lang": "zh", "label": "Fibonacci 数列" }]
    });
    assert!(serde_json::from_value::<SemanticEntityDraft>(base.clone()).is_ok());
    let mut with_trust = base.clone();
    with_trust["trust"] = json!({});
    assert!(serde_json::from_value::<SemanticEntityDraft>(with_trust).is_err());
    let mut kind = base.clone();
    kind["semantic_kind"] = json!("nonexistent_kind");
    assert!(serde_json::from_value::<SemanticEntityDraft>(kind).is_err());
    let mut with_promo = base;
    with_promo["promotion_status"] = json!("promoted_multi_instance");
    assert!(serde_json::from_value::<SemanticEntityDraft>(with_promo).is_err());
}

#[test]
fn e1_subclasses_round_trip_and_reject_deferred_fields() {
    let obj_draft: SemanticEntityDraft = serde_json::from_value(json!({
        "semantic_kind": "mathematical_object",
        "home_theory": "mathscape:semantic-entity/t",
        "preferred_labels": [
            { "lang": "zh", "label": "数列 2^n" },
            { "lang": "en", "label": "Sequence 2^n" }
        ],
        "mathematical_object": {
            "canonical_type": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" },
            "defining_properties": [{ "text": "$a_0 = 1, a_{n+1} = 2a_n$" }]
        }
    }))
    .unwrap();
    let proof_draft: SemanticEntityDraft = serde_json::from_value(json!({
        "semantic_kind": "proof",
        "home_theory": "mathscape:semantic-entity/t",
        "preferred_labels": [{ "lang": "zh", "label": "母函数证法" }],
        "proof": {
            "target_declaration": "mathscape:semantic-entity/d",
            "proof_strategy_kind": "generating_function",
            "outline_steps": [{ "step_id": "s1", "summary": { "text": "定义 A(x)" } }]
        }
    }))
    .unwrap();
    let method_draft: SemanticEntityDraft = serde_json::from_value(json!({
        "semantic_kind": "method_pattern",
        "home_theory": "mathscape:semantic-entity/t",
        "preferred_labels": [{ "lang": "zh", "label": "普通母函数法" }],
        "method_pattern": {
            "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "常系数线性递推" } }],
            "input_contract": { "text": "递推与初值" },
            "output_contract": { "text": "有理母函数" },
            "instance_refs": ["mathscape:semantic-entity/p1"],
            "trigger_cues": [{ "text": "需要将离散递推转化为移位代数方程" }]
        }
    }))
    .unwrap();
    for (draft, expected_kind) in [
        (obj_draft, SemanticKind::MathematicalObject),
        (proof_draft, SemanticKind::Proof),
        (method_draft, SemanticKind::MethodPattern),
    ] {
        assert_eq!(draft.semantic_kind, expected_kind);
        let entity = SemanticEntity {
            draft,
            structural_completeness: (expected_kind == SemanticKind::Proof)
                .then_some(ProofCompleteness::OutlineOnly),
            promotion_status: (expected_kind == SemanticKind::MethodPattern)
                .then_some(MethodPromotionStatus::CandidateSingleInstance),
            trust: semantic_trust(AlignmentStatus::Unmatched, &actor()),
        };
        let encoded = serde_json::to_value(SemanticPayload::SemanticEntity(entity)).unwrap();
        let decoded: SemanticPayload = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.entity_kind(), EntityKind::SemanticEntity);
    }
    // Deferred E3/E4 fields stay rejected until their slices land.
    assert!(
        serde_json::from_value::<ProofBody>(json!({
            "target_declaration": "mathscape:semantic-entity/d",
            "proof_strategy_kind": "direct",
            "outline_steps": [],
            "formal_evidence_refs": ["mathscape:evidence/x"]
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<MethodPatternBody>(json!({
            "input_contract": { "text": "a" },
            "output_contract": { "text": "b" },
            "macro_refs": ["mathscape:macro/x"]
        }))
        .is_err()
    );
    assert_eq!(
        crate::MapEditPayload(json!({ "payload_kind": "unknown_future_kind" })).try_entity_kind(),
        None
    );
    assert_eq!(
        crate::MapEditPayload(json!({ "payload_kind": "semantic_unit" })).try_entity_kind(),
        Some(EntityKind::SourceSemanticUnit)
    );
}

#[test]
fn edit_changes_have_no_identity_fields() {
    assert!(
        serde_json::from_value::<AlignmentChanges>(json!({ "target": "mathscape:x/y" })).is_err()
    );
    assert!(
        serde_json::from_value::<SemanticEntityChanges>(json!({ "semantic_kind": "theory" }))
            .is_err()
    );
    assert!(
        serde_json::from_value::<SemanticEntityChanges>(json!({
            "home_theory": "mathscape:semantic-entity/new-theory",
            "aliases": ["linear recurrence", "递推数列"]
        }))
        .is_ok()
    );
    assert!(serde_json::from_value::<DebtChanges>(json!({ "attached_to": "x" })).is_err());
    let changes: AlignmentChanges = serde_json::from_value(json!({
        "relation": "overlaps_with",
        "map_label": { "action": "clear" }
    }))
    .unwrap();
    assert_eq!(changes.relation, Some(AlignmentRelation::OverlapsWith));
    assert!(matches!(changes.map_label, crate::FieldChange::Clear));
}

#[test]
fn e2_proof_local_types_round_trip_and_reject_server_fields() {
    let ctx_draft: ProofContextDraft = serde_json::from_value(json!({
        "parent_context": null,
        "dialect_scope": "mathscape:dialect-scope/s",
        "branch_label": "a != 0",
        "introduced_locals": [{ "name": "a", "type": "ℝ", "role": "parameter" }],
        "introduced_assumptions": [{
            "assumption_id": "a_ne_0",
            "surface_statement": { "text": "$a \\ne 0$" },
            "explicitness": "explicit"
        }]
    }))
    .unwrap();
    assert!(
        serde_json::from_value::<ProofContextDraft>(json!({
            "dialect_scope": "mathscape:dialect-scope/s",
            "effective_context_hash": "sha256:fake"
        }))
        .is_err()
    );
    let expr_draft: ExpressionCandidateDraft = serde_json::from_value(json!({
        "surface_latex": "x = b / a",
        "dialect_scope": "mathscape:dialect-scope/s",
        "proof_context": "mathscape:proof-context/c",
        "candidate_status": "disambiguated"
    }))
    .unwrap();
    assert!(expr_draft.candidate_status.agent_writable());
    assert!(!ExpressionCandidateStatus::Typechecked.agent_writable());
    assert!(
        serde_json::from_value::<ExpressionCandidateDraft>(json!({
            "surface_latex": "x = b / a",
            "dialect_scope": "mathscape:dialect-scope/s",
            "candidate_status": "parsed",
            "typed_ast_artifact": "mathscape:artifact/fake"
        }))
        .is_err()
    );
    let state_draft: ProofStateDraft = serde_json::from_value(json!({
        "context": "mathscape:proof-context/c",
        "state_kind": "open",
        "goals": ["mathscape:expression-candidate/e"]
    }))
    .unwrap();
    let tr_draft: ProofTransitionDraft = serde_json::from_value(json!({
        "transition_kind": "apply",
        "input_states": ["mathscape:proof-state/s1"],
        "output_states": ["mathscape:proof-state/s2"],
        "operator_label": "同除以 a",
        "used_assumptions": [{ "proof_context": "mathscape:proof-context/c", "assumption_id": "a_ne_0" }],
        "instantiations": [{ "binder": "c", "value_expr": "a^{-1}", "note": "左乘逆元" }],
        "evidence_refs": []
    }))
    .unwrap();
    assert_eq!(tr_draft.instantiations.len(), 1);
    for (payload, expected) in [
        (
            SemanticPayload::ProofContext(ProofContext {
                draft: ctx_draft,
                effective_context_hash: format!("sha256:{}", "0".repeat(64)),
            }),
            EntityKind::ProofContext,
        ),
        (
            SemanticPayload::ProofState(ProofState {
                draft: state_draft,
                trust: semantic_trust(AlignmentStatus::Unmatched, &actor()),
            }),
            EntityKind::ProofState,
        ),
        (
            SemanticPayload::ProofTransition(ProofTransition {
                draft: tr_draft,
                trust: semantic_trust(AlignmentStatus::Unmatched, &actor()),
            }),
            EntityKind::ProofTransition,
        ),
        (
            SemanticPayload::ExpressionCandidate(ExpressionCandidate {
                draft: expr_draft,
                typed_ast_artifact: None,
                typecheck_evidence: None,
                trust: semantic_trust(AlignmentStatus::Unmatched, &actor()),
            }),
            EntityKind::ExpressionCandidate,
        ),
    ] {
        let encoded = serde_json::to_value(&payload).unwrap();
        assert_eq!(
            crate::MapEditPayload(encoded.clone()).try_entity_kind(),
            Some(expected)
        );
        let decoded: SemanticPayload = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.entity_kind(), expected);
        assert_eq!(
            DomainPayload::Semantic(decoded).payload_shape(),
            PayloadShape::Entity
        );
    }
    // ProofTransitionChanges / ExpressionCandidateChanges reject identity fields.
    assert!(
        serde_json::from_value::<ProofTransitionChanges>(json!({ "input_states": [] })).is_err()
    );
    assert!(
        serde_json::from_value::<ExpressionCandidateChanges>(json!({ "surface_latex": "x" }))
            .is_err()
    );
    // SemanticEntityChanges rejects immutable `root_state` and accepts `transition_refs`.
    assert!(serde_json::from_value::<SemanticEntityChanges>(json!({ "root_state": "x" })).is_err());
    assert!(
        serde_json::from_value::<SemanticEntityChanges>(json!({
            "transition_refs": ["mathscape:proof-transition/t1"],
            "terminal_state_refs": ["mathscape:proof-state/s2"]
        }))
        .is_ok()
    );
}
