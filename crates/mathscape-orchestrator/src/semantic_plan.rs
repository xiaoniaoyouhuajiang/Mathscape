//! Semantic-layer planning (docs/semantic-write-contract.md S4–S7).
//!
//! Pure functions shared by `propose_changes` (staging), the Desktop
//! preview / accept pipeline and tests. Only deterministic checks block;
//! mathematical judgement becomes a map debt or a non-blocking review item.
use mathscape_domain::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Blocking diagnostic with a contract failure code (S5.1).
fn fail(id: &str, code: &str, message: impl Into<String>) -> ImpactDiagnostic {
    ImpactDiagnostic {
        code: code.into(),
        object_id: Some(id.into()),
        message: message.into(),
    }
}

pub const SEMANTIC_KINDS: [&str; 16] = [
    "SemanticEntity",
    "Alignment",
    "Debt",
    "DialectScope",
    "RepresentationCore",
    "RepresentationBinding",
    "ProofContext",
    "ProofState",
    "ProofTransition",
    "ExpressionCandidate",
    "Evidence",
    "OperationalProfile",
    "TheoryAdapter",
    "Inference",
    "Transport",
    "Macro",
];

/// Derives a deterministic, URL-fragment-safe `symbol_id` from a `LocalSymbolEntry::symbol`
/// string when omitted by older/legacy callers (E3.1).
pub fn derive_local_symbol_id(symbol: &str) -> String {
    let trimmed = symbol.trim();
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('_');
            prev_sep = true;
        }
    }
    while slug.ends_with('_') {
        slug.pop();
    }
    let digest = format!(
        "{:x}",
        Sha256::digest(format!("local-symbol-v1:{trimmed}").as_bytes())
    );
    let short = &digest[..8];
    if slug.is_empty() {
        format!("sym_{short}")
    } else if slug.len() > 40 {
        format!("{}_{short}", &slug[..40])
    } else {
        slug
    }
}

fn fill_local_symbol_ids(entries: &mut [LocalSymbolEntry]) {
    let mut used: BTreeSet<String> = entries
        .iter()
        .filter_map(|e| e.symbol_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for entry in entries.iter_mut() {
        if let Some(ref existing) = entry.symbol_id {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                entry.symbol_id = Some(trimmed.to_owned());
                continue;
            }
        }
        let base = derive_local_symbol_id(&entry.symbol);
        let mut candidate = base.clone();
        let mut idx = 2usize;
        while !used.insert(candidate.clone()) {
            candidate = format!("{base}_{idx}");
            idx += 1;
        }
        entry.symbol_id = Some(candidate);
    }
}

/// Returns all addressable `symbol_id`s declared in a `DialectScope` (supporting
/// legacy rows without explicit `symbol_id` via [`derive_local_symbol_id`]).
pub fn scope_symbol_ids(scope: &MapEditObject) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for sym in scope.payload["payload"]["local_symbols"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(sid) = sym["symbol_id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.insert(sid.to_owned());
        } else if let Some(name) = sym["symbol"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.insert(derive_local_symbol_id(name));
        }
    }
    out
}

fn is_valid_fragment_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && !key
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '#' | '/'))
}

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_valid_receipt_id(kind: &str, id: &str) -> bool {
    match kind {
        "sage_receipt" => id
            .strip_prefix("mathscape:sage-receipt/")
            .is_some_and(is_lower_hex_64),
        "lean_receipt" => id.strip_prefix("mathscape:lean-receipt/").is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 160
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }),
        "scene" => id
            .strip_prefix("mathscape:scene/")
            .is_some_and(is_lower_hex_64),
        "sketch" => id
            .strip_prefix("mathscape:sketch/")
            .is_some_and(is_lower_hex_64),
        _ => false,
    }
}

fn evidence_verification_tag(draft: &EvidenceDraft) -> &'static str {
    match draft.evidence_kind {
        EvidenceKind::SourceQuote => "source_excerpt",
        EvidenceKind::Computation => "sage_receipt_backed",
        EvidenceKind::Counterexample => {
            if draft.receipt_refs.is_empty() {
                "unverified_witness"
            } else {
                "receipt_backed_witness"
            }
        }
        EvidenceKind::LlmAnalysis => "non_proof_analysis",
        EvidenceKind::Typecheck => "lean_typecheck_receipt",
        EvidenceKind::KernelCertificate => "lean_kernel_receipt",
        EvidenceKind::ParserOutput => "parser_output",
        EvidenceKind::HumanReview => "human_review",
    }
}

fn scope_is_ancestor_or_self(
    final_map: &BTreeMap<String, MapEditObject>,
    candidate_ancestor: &str,
    scope_id: &str,
) -> bool {
    let mut seen = BTreeSet::new();
    let mut current = Some(scope_id);
    while let Some(cid) = current {
        if cid == candidate_ancestor {
            return true;
        }
        if !seen.insert(cid) {
            return false;
        }
        current = final_map
            .get(cid)
            .filter(|o| active(o) && o.kind == "DialectScope")
            .and_then(|o| o.payload["payload"]["parent_scope"].as_str());
    }
    false
}

fn object_guard_ids(obj: &MapEditObject) -> BTreeSet<String> {
    let p = &obj.payload["payload"];
    let mut out = BTreeSet::new();
    let lists: Vec<&Value> = match obj.kind.as_str() {
        "SemanticEntity" => vec![
            &p["declaration"]["guards"],
            &p["problem_schema"]["guards"],
            &p["method_pattern"]["applicability_guards"],
        ],
        "TheoryAdapter" => vec![&p["required_guards"], &p["inverse_guards"]],
        "Transport" => vec![&p["preconditions"]],
        _ => vec![],
    };
    for list in lists {
        for g in list.as_array().into_iter().flatten() {
            if let Some(gid) = g["guard_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.insert(gid.to_owned());
            }
        }
    }
    out
}

pub fn is_semantic_kind(kind: &str) -> bool {
    SEMANTIC_KINDS.contains(&kind)
}

fn active(o: &MapEditObject) -> bool {
    crate::source_integrity::is_live(o)
}

fn semantic<T: serde::de::DeserializeOwned>(o: &MapEditObject) -> Result<T, String> {
    serde_json::from_value(o.payload["payload"].clone()).map_err(|e| e.to_string())
}

fn store(out: &mut MapEditObject, kind: &str, payload: SemanticPayload) {
    out.kind = kind.into();
    out.payload = serde_json::to_value(payload).expect("semantic payload serializes");
}

fn baseline_is_agent_writable(baseline: &Option<MathlibBaseline>) -> bool {
    baseline
        .as_ref()
        .is_none_or(|b| b.status == BaselineStatus::Unchecked && b.checked.is_none())
}

fn sorted_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.clone(), sorted_json(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_json).collect()),
        other => other.clone(),
    }
}

/// Canonical hash of one `ProofContext` delta (E2.1).
/// `branch_label` and `plain_note` are deliberately excluded so structurally
/// identical contexts hash identically regardless of wording or entry order.
pub fn compute_effective_context_hash(draft: &ProofContextDraft) -> String {
    let mut locals: Vec<Value> = draft
        .introduced_locals
        .iter()
        .map(|b| sorted_json(&serde_json::to_value(b).expect("binder serializes")))
        .collect();
    locals.sort_by_key(|v| serde_json::to_string(v).expect("sorted json serializes"));
    let mut assumptions: Vec<Value> = draft
        .introduced_assumptions
        .iter()
        .map(|a| sorted_json(&serde_json::to_value(a).expect("assumption serializes")))
        .collect();
    assumptions.sort_by_key(|v| serde_json::to_string(v).expect("sorted json serializes"));
    let mut discharged: Vec<(&str, &str)> = draft
        .discharged_assumptions
        .iter()
        .map(|r| (r.proof_context.as_str(), r.assumption_id.as_str()))
        .collect();
    discharged.sort();
    discharged.dedup();
    let tuple = json!([
        "proof-context-v1",
        draft.parent_context,
        draft.dialect_scope,
        draft.representation_binding,
        locals,
        assumptions,
        discharged,
    ]);
    format!(
        "sha256:{:x}",
        Sha256::digest(serde_json::to_vec(&tuple).expect("context tuple serializes"))
    )
}

/// Walks the `parent_context` chain starting at `context_id` (inclusive).
/// Returns `(chain_from_root_to_self, has_cycle)`.
fn context_chain<'a>(
    contexts: &BTreeMap<&'a str, (&'a Value, bool)>,
    context_id: &'a str,
) -> (Vec<&'a str>, bool) {
    let mut reversed = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current = Some(context_id);
    while let Some(cid) = current {
        if !seen.insert(cid) {
            return (Vec::new(), true);
        }
        let Some((payload, is_live)) = contexts.get(cid) else {
            break;
        };
        if !*is_live {
            break;
        }
        reversed.push(cid);
        current = payload["parent_context"].as_str();
    }
    reversed.reverse();
    (reversed, false)
}

/// Materializes active assumptions of `context_id` along its ancestor chain
/// (root → self), excluding items discharged by `discharged_assumptions`.
/// Returns an empty vector if `context_id` is absent or part of a cycle.
pub fn materialize_effective_assumptions_from_map<'a>(
    contexts: &BTreeMap<&'a str, (&'a Value, bool)>,
    context_id: &'a str,
) -> Vec<Value> {
    let (chain, cyclic) = context_chain(contexts, context_id);
    if cyclic {
        return Vec::new();
    }
    let mut active_list: Vec<((String, String), Value)> = Vec::new();
    for cid in chain {
        let Some((payload, _)) = contexts.get(cid) else {
            continue;
        };
        for item in payload["introduced_assumptions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(aid) = item["assumption_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let key = (cid.to_owned(), aid.to_owned());
            if active_list.iter().any(|(existing, _)| existing == &key) {
                continue;
            }
            let mut entry = serde_json::Map::new();
            entry.insert("proof_context".into(), json!(cid));
            entry.insert("assumption_id".into(), json!(aid));
            entry.insert("fragment".into(), json!(format!("{cid}#asm/{aid}")));
            entry.insert(
                "surface_statement".into(),
                item["surface_statement"].clone(),
            );
            entry.insert(
                "explicitness".into(),
                item.get("explicitness")
                    .cloned()
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| json!("explicit")),
            );
            if let Some(expr) = item.get("expression").filter(|v| !v.is_null()) {
                entry.insert("expression".into(), expr.clone());
            }
            if let Some(evs) = item
                .get("evidence_refs")
                .and_then(Value::as_array)
                .filter(|v| !v.is_empty())
            {
                entry.insert("evidence_refs".into(), Value::Array(evs.clone()));
            }
            active_list.push((key, Value::Object(entry)));
        }
        for discharged in payload["discharged_assumptions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(dc) = discharged["proof_context"].as_str() else {
                continue;
            };
            let Some(da) = discharged["assumption_id"].as_str() else {
                continue;
            };
            active_list.retain(|((pc, aid), _)| !(pc == dc && aid == da));
        }
    }
    active_list.into_iter().map(|(_, entry)| entry).collect()
}

fn proof_context_map(
    final_map: &BTreeMap<String, MapEditObject>,
) -> BTreeMap<&str, (&Value, bool)> {
    final_map
        .iter()
        .filter(|(_, o)| o.kind == "ProofContext")
        .map(|(id, o)| (id.as_str(), (&o.payload["payload"], active(o))))
        .collect()
}

/// Materializes effective assumptions from a `MapEditObject` snapshot map.
pub fn materialize_effective_assumptions(
    final_map: &BTreeMap<String, MapEditObject>,
    context_id: &str,
) -> Vec<Value> {
    let contexts = proof_context_map(final_map);
    materialize_effective_assumptions_from_map(&contexts, context_id)
}

/// Applies one semantic operation to `out` (the current object, or an empty
/// shell for a create). Returns `None` for non-semantic operations.
pub fn apply(
    op: &UserChangeOperation,
    out: &mut MapEditObject,
    actor: &ActorRef,
) -> Option<Result<(), ImpactDiagnostic>> {
    if matches!(
        op,
        UserChangeOperation::CreateSourceUnit { .. }
            | UserChangeOperation::CreateSourceRelation { .. }
            | UserChangeOperation::CreateSourceSpan { .. }
            | UserChangeOperation::EditSourceUnit { .. }
            | UserChangeOperation::EditSourceRelation { .. }
            | UserChangeOperation::RetireObject { .. }
    ) {
        return None;
    }
    let id = op.object_id().to_owned();
    let expect_kind = |out: &MapEditObject, kind: &str| -> Result<(), ImpactDiagnostic> {
        if out.kind == kind {
            Ok(())
        } else {
            Err(fail(
                &id,
                "invalid_reference_kind",
                format!("目标不是 {kind}"),
            ))
        }
    };
    let result = (|| -> Result<(), ImpactDiagnostic> {
        if op.is_server_only() && actor.as_str() != MATHLIB_BASELINE_ACTOR {
            return Err(fail(
                &id,
                "server_only_operation",
                "mathlib 核对结果只能由服务端写入",
            ));
        }
        if op.is_user_only() && actor.as_str().starts_with("agent:") {
            return Err(fail(
                &id,
                "user_only_operation",
                "审阅结论与结账只能由用户在审阅页写入",
            ));
        }
        match op {
            UserChangeOperation::CreateSemanticEntity { draft, .. } => {
                if !baseline_is_agent_writable(&draft.mathlib_baseline) {
                    return Err(fail(
                        &id,
                        "forbidden_baseline_status",
                        "mathlib 基线只能写 unchecked；confirmed / not_found 只由服务端核对后写入",
                    ));
                }
                let structural_completeness = (draft.semantic_kind == SemanticKind::Proof)
                    .then_some(ProofCompleteness::OutlineOnly);
                let promotion_status = (draft.semantic_kind == SemanticKind::MethodPattern)
                    .then_some(MethodPromotionStatus::CandidateSingleInstance);
                store(
                    out,
                    "SemanticEntity",
                    SemanticPayload::SemanticEntity(SemanticEntity {
                        draft: draft.clone(),
                        structural_completeness,
                        promotion_status,
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditSemanticEntity { changes, .. } => {
                expect_kind(out, "SemanticEntity")?;
                let mut entity: SemanticEntity =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(labels) = &changes.preferred_labels {
                    entity.draft.preferred_labels = labels.clone();
                }
                if let Some(aliases) = &changes.aliases {
                    entity.draft.aliases = aliases.clone();
                }
                if let Some(home_theory) = &changes.home_theory {
                    if entity.draft.semantic_kind == SemanticKind::Theory {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "理论本身不能挂在另一个 home_theory 下",
                        ));
                    }
                    entity.draft.home_theory = Some(home_theory.clone());
                }
                changes.plain_label.apply_to(&mut entity.draft.plain_label);
                changes.description.apply_to(&mut entity.draft.description);
                if let Some(conventions) = &changes.conventions {
                    let old = &entity.draft.conventions;
                    let keeps_values = conventions.len() >= old.len()
                        && old.iter().zip(conventions).all(|(a, b)| {
                            a.key == b.key && a.subject == b.subject && a.value == b.value
                        });
                    if !keeps_values {
                        return Err(fail(
                            &id,
                            "identity_field_edit",
                            "约定注记只能补充说明或追加，不能改动已有约定的 key / subject / value；要改约定请新建共享对象",
                        ));
                    }
                    entity.draft.conventions = conventions.clone();
                }
                if !changes.mathlib_baseline.is_keep() {
                    let mut baseline = entity.draft.mathlib_baseline.clone();
                    changes.mathlib_baseline.apply_to(&mut baseline);
                    if !baseline_is_agent_writable(&baseline) {
                        return Err(fail(
                            &id,
                            "forbidden_baseline_status",
                            "mathlib 基线只能写 unchecked；confirmed / not_found 只由服务端核对后写入",
                        ));
                    }
                    entity.draft.mathlib_baseline = baseline;
                }
                if let Some(uses) = &changes.uses_entities {
                    if let Some(d) = entity.draft.declaration.as_mut() {
                        d.uses_entities = uses.clone();
                    } else if let Some(p) = entity.draft.problem_schema.as_mut() {
                        p.uses_entities = uses.clone();
                    } else if let Some(m) = entity.draft.mathematical_object.as_mut() {
                        m.uses_entities = uses.clone();
                    } else if let Some(pr) = entity.draft.proof.as_mut() {
                        pr.uses_entities = uses.clone();
                    } else if let Some(mp) = entity.draft.method_pattern.as_mut() {
                        mp.uses_entities = uses.clone();
                    } else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 declaration / problem_schema / mathematical_object / proof / method_pattern 有 uses_entities",
                        ));
                    }
                }
                if let Some(exclusions) = &changes.exclusions {
                    if let Some(d) = entity.draft.declaration.as_mut() {
                        d.exclusions = exclusions.clone();
                    } else if let Some(p) = entity.draft.problem_schema.as_mut() {
                        p.exclusions = exclusions.clone();
                    } else if let Some(m) = entity.draft.mathematical_object.as_mut() {
                        m.exclusions = exclusions.clone();
                    } else if let Some(mp) = entity.draft.method_pattern.as_mut() {
                        mp.exclusions = exclusions.clone();
                    } else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 declaration / problem_schema / mathematical_object / method_pattern 有 exclusions",
                        ));
                    }
                }
                if let Some(steps) = &changes.outline_steps {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(&id, "invalid_arg", "只有 proof 有 outline_steps"));
                    };
                    pr.outline_steps = steps.clone();
                }
                if let Some(transitions) = &changes.transition_refs {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(&id, "invalid_arg", "只有 proof 有 transition_refs"));
                    };
                    pr.transition_refs = transitions.clone();
                }
                if let Some(terminals) = &changes.terminal_state_refs {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 proof 有 terminal_state_refs",
                        ));
                    };
                    pr.terminal_state_refs = terminals.clone();
                }
                if let Some(methods) = &changes.method_patterns_used {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 proof 有 method_patterns_used",
                        ));
                    };
                    pr.method_patterns_used = methods.clone();
                }
                if let Some(evs) = &changes.formal_evidence_refs {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 proof 有 formal_evidence_refs",
                        ));
                    };
                    pr.formal_evidence_refs = evs.clone();
                }
                if let Some(infs) = &changes.inference_refs {
                    let Some(pr) = entity.draft.proof.as_mut() else {
                        return Err(fail(&id, "invalid_arg", "只有 proof 有 inference_refs"));
                    };
                    pr.inference_refs = infs.clone();
                }
                if let Some(steps) = &changes.skeleton_steps {
                    let Some(mp) = entity.draft.method_pattern.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 method_pattern 有 skeleton_steps",
                        ));
                    };
                    mp.skeleton_steps = steps.clone();
                }
                if let Some(instances) = &changes.instance_refs {
                    let Some(mp) = entity.draft.method_pattern.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 method_pattern 有 instance_refs",
                        ));
                    };
                    mp.instance_refs = instances.clone();
                }
                if let Some(cues) = &changes.trigger_cues {
                    let Some(mp) = entity.draft.method_pattern.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 method_pattern 有 trigger_cues",
                        ));
                    };
                    mp.trigger_cues = cues.clone();
                }
                if let Some(reps) = &changes.uses_representations {
                    let Some(mp) = entity.draft.method_pattern.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 method_pattern 有 uses_representations",
                        ));
                    };
                    mp.uses_representations = reps.clone();
                }
                if let Some(macros) = &changes.macro_refs {
                    let Some(mp) = entity.draft.method_pattern.as_mut() else {
                        return Err(fail(
                            &id,
                            "invalid_arg",
                            "只有 method_pattern 有 macro_refs",
                        ));
                    };
                    mp.macro_refs = macros.clone();
                }
                store(
                    out,
                    "SemanticEntity",
                    SemanticPayload::SemanticEntity(entity),
                );
            }
            UserChangeOperation::CreateAlignment { draft, .. } => {
                if !draft.status.agent_writable() {
                    return Err(fail(
                        &id,
                        "forbidden_alignment_status",
                        "对齐状态不能直接写成已审核 / 已确认 / 形式相关 / 拒绝 / 取代；这些只由用户或系统设置",
                    ));
                }
                store(
                    out,
                    "Alignment",
                    SemanticPayload::Alignment(Alignment {
                        trust: semantic_trust(draft.status.trust_axis(), actor),
                        draft: draft.clone(),
                        reviewed: None,
                    }),
                );
            }
            UserChangeOperation::EditAlignment { changes, .. } => {
                expect_kind(out, "Alignment")?;
                let mut a: Alignment = semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                let before = a.draft.clone();
                let d = &mut a.draft;
                if let Some(v) = changes.relation {
                    d.relation = v;
                }
                if let Some(v) = &changes.source_context {
                    d.source_context = v.clone();
                }
                changes.target_context.apply_to(&mut d.target_context);
                if let Some(v) = &changes.target_branches {
                    d.target_branches = v.clone();
                }
                if let Some(v) = &changes.target_guards {
                    d.target_guards = v.clone();
                }
                changes.theory_adapter.apply_to(&mut d.theory_adapter);
                if let Some(v) = &changes.parameter_map {
                    d.parameter_map = v.clone();
                }
                if let Some(v) = &changes.term_index_map {
                    d.term_index_map = v.clone();
                }
                if let Some(v) = &changes.required_assumptions {
                    d.required_assumptions = v.clone();
                }
                if let Some(v) = &changes.lost_information {
                    d.lost_information = v.clone();
                }
                if let Some(v) = &changes.evidence_spans {
                    d.evidence_spans = v.clone();
                }
                if let Some(v) = &changes.evidence_refs {
                    d.evidence_refs = v.clone();
                }
                changes.map_label.apply_to(&mut d.map_label);
                changes.plain_note.apply_to(&mut d.plain_note);
                match changes.status {
                    Some(status) if !status.agent_writable() => {
                        return Err(fail(
                            &id,
                            "forbidden_alignment_status",
                            "edit 只能写 Agent 可写的对齐状态",
                        ));
                    }
                    Some(status) => d.status = status,
                    None => {
                        // A user's review covers the content it saw. When the
                        // content changes, the review no longer applies.
                        let content_changed = {
                            let mut a = before.clone();
                            let mut b = d.clone();
                            a.map_label = None;
                            b.map_label = None;
                            a.plain_note = None;
                            b.plain_note = None;
                            a != b
                        };
                        if content_changed && !d.status.agent_writable() {
                            d.status = AlignmentReviewStatus::RetrievedCandidate;
                        }
                    }
                }
                if !d.status.user_reviewable() || d.status.agent_writable() {
                    a.reviewed = None;
                }
                a.trust = semantic_trust(a.draft.status.trust_axis(), actor);
                store(out, "Alignment", SemanticPayload::Alignment(a));
            }
            UserChangeOperation::CreateDebt { draft, .. } => {
                if !draft.status.agent_writable() {
                    return Err(fail(
                        &id,
                        "forbidden_debt_status",
                        "新建的账只能是 open 或 claimed_paid；paid / waived 只能由用户在审核页设置",
                    ));
                }
                store(
                    out,
                    "Debt",
                    SemanticPayload::Debt(DebtRecord {
                        draft: draft.clone(),
                        settled: None,
                    }),
                );
            }
            UserChangeOperation::EditDebt { changes, .. } => {
                expect_kind(out, "Debt")?;
                let mut debt: DebtRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(status) = changes.status {
                    if !status.agent_writable() || !debt.draft.status.agent_writable() {
                        return Err(fail(
                            &id,
                            "forbidden_debt_status",
                            "edit 只能在 open 与 claimed_paid 之间切换；paid / waived 只能由用户设置",
                        ));
                    }
                    debt.draft.status = status;
                }
                if let Some(v) = &changes.paid_by {
                    debt.draft.paid_by = v.clone();
                }
                if let Some(v) = &changes.obligation {
                    debt.draft.obligation = v.clone();
                }
                changes.failure_note.apply_to(&mut debt.draft.failure_note);
                changes.payoff_hint.apply_to(&mut debt.draft.payoff_hint);
                store(out, "Debt", SemanticPayload::Debt(debt));
            }
            UserChangeOperation::CreateDialectScope { draft, .. } => {
                let mut draft = draft.clone();
                fill_local_symbol_ids(&mut draft.local_symbols);
                store(
                    out,
                    "DialectScope",
                    SemanticPayload::DialectScope(DialectScope { draft }),
                );
            }
            UserChangeOperation::EditDialectScope { changes, .. } => {
                expect_kind(out, "DialectScope")?;
                let mut scope: DialectScope =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.label {
                    scope.draft.label = v.clone();
                }
                if let Some(v) = &changes.conventions {
                    scope.draft.conventions = v.clone();
                }
                if let Some(v) = &changes.local_symbols {
                    let mut syms = v.clone();
                    fill_local_symbol_ids(&mut syms);
                    scope.draft.local_symbols = syms;
                }
                store(out, "DialectScope", SemanticPayload::DialectScope(scope));
            }
            UserChangeOperation::CreateRepresentationCore { draft, .. } => {
                if !baseline_is_agent_writable(&draft.mathlib_baseline) {
                    return Err(fail(
                        &id,
                        "forbidden_baseline_status",
                        "mathlib 基线只能写 unchecked；confirmed / not_found 只由服务端核对后写入",
                    ));
                }
                store(
                    out,
                    "RepresentationCore",
                    SemanticPayload::RepresentationCore(RepresentationCore {
                        draft: draft.clone(),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditRepresentationCore { changes, .. } => {
                expect_kind(out, "RepresentationCore")?;
                let mut core: RepresentationCore =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(home_theory) = &changes.home_theory {
                    core.draft.home_theory = home_theory.clone();
                }
                if let Some(labels) = &changes.preferred_labels {
                    core.draft.preferred_labels = labels.clone();
                }
                if let Some(aliases) = &changes.aliases {
                    core.draft.aliases = aliases.clone();
                }
                changes.plain_label.apply_to(&mut core.draft.plain_label);
                changes
                    .represented_object
                    .apply_to(&mut core.draft.represented_object);
                if let Some(operations) = &changes.operations {
                    core.draft.operations = operations.clone();
                }
                if let Some(invariants) = &changes.invariants_and_domain {
                    core.draft.invariants_and_domain = invariants.clone();
                }
                if let Some(conventions) = &changes.conventions {
                    let old = &core.draft.conventions;
                    let keeps_values = conventions.len() >= old.len()
                        && old.iter().zip(conventions).all(|(a, b)| {
                            a.key == b.key && a.subject == b.subject && a.value == b.value
                        });
                    if !keeps_values {
                        return Err(fail(
                            &id,
                            "identity_field_edit",
                            "约定注记只能补充说明或追加，不能改动已有约定的 key / subject / value；要改约定请新建表示核",
                        ));
                    }
                    core.draft.conventions = conventions.clone();
                }
                if !changes.mathlib_baseline.is_keep() {
                    let mut baseline = core.draft.mathlib_baseline.clone();
                    changes.mathlib_baseline.apply_to(&mut baseline);
                    if !baseline_is_agent_writable(&baseline) {
                        return Err(fail(
                            &id,
                            "forbidden_baseline_status",
                            "mathlib 基线只能写 unchecked；confirmed / not_found 只由服务端核对后写入",
                        ));
                    }
                    core.draft.mathlib_baseline = baseline;
                }
                if let Some(uses) = &changes.uses_entities {
                    core.draft.uses_entities = uses.clone();
                }
                changes
                    .default_profile
                    .apply_to(&mut core.draft.default_profile);
                changes.description.apply_to(&mut core.draft.description);
                store(
                    out,
                    "RepresentationCore",
                    SemanticPayload::RepresentationCore(core),
                );
            }
            UserChangeOperation::CreateRepresentationBinding { draft, .. } => {
                if !draft.status.agent_writable() {
                    return Err(fail(
                        &id,
                        "forbidden_alignment_status",
                        "表示绑定状态不能直接写成已审核 / 已确认 / 形式相关 / 拒绝 / 取代；这些只由用户或系统设置",
                    ));
                }
                store(
                    out,
                    "RepresentationBinding",
                    SemanticPayload::RepresentationBinding(RepresentationBinding {
                        trust: semantic_trust(draft.status.trust_axis(), actor),
                        draft: draft.clone(),
                        reviewed: None,
                    }),
                );
            }
            UserChangeOperation::EditRepresentationBinding { changes, .. } => {
                expect_kind(out, "RepresentationBinding")?;
                let mut b: RepresentationBinding =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                let before = b.draft.clone();
                let d = &mut b.draft;
                if let Some(v) = &changes.symbol_map {
                    d.symbol_map = v.clone();
                }
                changes.theory_adapter.apply_to(&mut d.theory_adapter);
                changes
                    .operational_profile
                    .apply_to(&mut d.operational_profile);
                if let Some(v) = &changes.index_and_domain_adaptations {
                    d.index_and_domain_adaptations = v.clone();
                }
                if let Some(v) = &changes.lost_information {
                    d.lost_information = v.clone();
                }
                if let Some(v) = &changes.evidence_spans {
                    d.evidence_spans = v.clone();
                }
                if let Some(v) = &changes.evidence_refs {
                    d.evidence_refs = v.clone();
                }
                changes.map_label.apply_to(&mut d.map_label);
                changes.plain_note.apply_to(&mut d.plain_note);
                match changes.status {
                    Some(status) if !status.agent_writable() => {
                        return Err(fail(
                            &id,
                            "forbidden_alignment_status",
                            "edit 只能写 Agent 可写的表示绑定状态",
                        ));
                    }
                    Some(status) => d.status = status,
                    None => {
                        let content_changed = {
                            let mut a = before;
                            let mut c = d.clone();
                            a.map_label = None;
                            c.map_label = None;
                            a.plain_note = None;
                            c.plain_note = None;
                            a != c
                        };
                        if content_changed && !d.status.agent_writable() {
                            d.status = AlignmentReviewStatus::RetrievedCandidate;
                        }
                    }
                }
                if !d.status.user_reviewable() || d.status.agent_writable() {
                    b.reviewed = None;
                }
                b.trust = semantic_trust(b.draft.status.trust_axis(), actor);
                store(
                    out,
                    "RepresentationBinding",
                    SemanticPayload::RepresentationBinding(b),
                );
            }
            UserChangeOperation::CreateProofContext { draft, .. } => {
                let effective_context_hash = compute_effective_context_hash(draft);
                store(
                    out,
                    "ProofContext",
                    SemanticPayload::ProofContext(ProofContext {
                        draft: draft.clone(),
                        effective_context_hash,
                    }),
                );
            }
            UserChangeOperation::CreateProofState { draft, .. } => {
                store(
                    out,
                    "ProofState",
                    SemanticPayload::ProofState(ProofState {
                        draft: draft.clone(),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::CreateProofTransition { draft, .. } => {
                store(
                    out,
                    "ProofTransition",
                    SemanticPayload::ProofTransition(ProofTransition {
                        draft: draft.clone(),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditProofTransition { changes, .. } => {
                expect_kind(out, "ProofTransition")?;
                let mut tr: ProofTransition =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.operator_label {
                    tr.draft.operator_label = v.clone();
                }
                if let Some(v) = &changes.used_assumptions {
                    tr.draft.used_assumptions = v.clone();
                }
                if let Some(v) = &changes.instantiations {
                    tr.draft.instantiations = v.clone();
                }
                if let Some(v) = &changes.used_entities {
                    tr.draft.used_entities = v.clone();
                }
                if let Some(v) = &changes.discharges_assumptions {
                    tr.draft.discharges_assumptions = v.clone();
                }
                changes.source_unit.apply_to(&mut tr.draft.source_unit);
                if let Some(v) = &changes.evidence_refs {
                    tr.draft.evidence_refs = v.clone();
                }
                changes.transport_ref.apply_to(&mut tr.draft.transport_ref);
                changes.plain_note.apply_to(&mut tr.draft.plain_note);
                tr.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(out, "ProofTransition", SemanticPayload::ProofTransition(tr));
            }
            UserChangeOperation::CreateExpressionCandidate { draft, .. } => {
                if !draft.candidate_status.agent_writable() {
                    return Err(fail(
                        &id,
                        "forbidden_candidate_status",
                        "candidate_status 不能直接写成 typechecked；该状态只由服务端类型检查后写入",
                    ));
                }
                store(
                    out,
                    "ExpressionCandidate",
                    SemanticPayload::ExpressionCandidate(ExpressionCandidate {
                        draft: draft.clone(),
                        typed_ast_artifact: None,
                        typecheck_evidence: None,
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditExpressionCandidate { changes, .. } => {
                expect_kind(out, "ExpressionCandidate")?;
                let mut expr: ExpressionCandidate =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(status) = changes.candidate_status {
                    if !status.agent_writable() {
                        return Err(fail(
                            &id,
                            "forbidden_candidate_status",
                            "edit 不能把 candidate_status 改成 typechecked；该状态只由服务端写入",
                        ));
                    }
                    expr.draft.candidate_status = status;
                }
                changes
                    .parsed_ast_artifact
                    .apply_to(&mut expr.draft.parsed_ast_artifact);
                if let Some(v) = &changes.source_spans {
                    expr.draft.source_spans = v.clone();
                }
                if let Some(v) = &changes.symbol_refs {
                    expr.draft.symbol_refs = v.clone();
                }
                changes.plain_note.apply_to(&mut expr.draft.plain_note);
                expr.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(
                    out,
                    "ExpressionCandidate",
                    SemanticPayload::ExpressionCandidate(expr),
                );
            }
            UserChangeOperation::CreateEvidence { draft, .. } => {
                if !draft.evidence_kind.agent_proposable() {
                    return Err(fail(
                        &id,
                        "forbidden_evidence_kind",
                        "parser_output 与 human_review 仅由系统解析或用户显式审核动作签发，提案不能创建",
                    ));
                }
                let tag = evidence_verification_tag(draft).to_owned();
                store(
                    out,
                    "Evidence",
                    SemanticPayload::Evidence(EvidenceRecord {
                        draft: draft.clone(),
                        verification_tag: Some(tag),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditEvidence { changes, .. } => {
                expect_kind(out, "Evidence")?;
                let mut ev: EvidenceRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                changes.summary.apply_to(&mut ev.draft.summary);
                if let Some(v) = &changes.supports {
                    ev.draft.supports = v.clone();
                }
                if let Some(v) = &changes.caveats {
                    ev.draft.caveats = v.clone();
                }
                ev.verification_tag = Some(evidence_verification_tag(&ev.draft).to_owned());
                ev.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(out, "Evidence", SemanticPayload::Evidence(ev));
            }
            UserChangeOperation::CreateOperationalProfile { draft, .. } => {
                store(
                    out,
                    "OperationalProfile",
                    SemanticPayload::OperationalProfile(OperationalProfile {
                        draft: draft.clone(),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditOperationalProfile { changes, .. } => {
                expect_kind(out, "OperationalProfile")?;
                let mut prof: OperationalProfile =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.label {
                    prof.draft.label = v.clone();
                }
                changes
                    .audience_kind
                    .apply_to(&mut prof.draft.audience_kind);
                if let Some(v) = &changes.preferred_operators {
                    prof.draft.preferred_operators = v.clone();
                }
                changes.cost_notes.apply_to(&mut prof.draft.cost_notes);
                changes.task_context.apply_to(&mut prof.draft.task_context);
                changes.description.apply_to(&mut prof.draft.description);
                prof.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(
                    out,
                    "OperationalProfile",
                    SemanticPayload::OperationalProfile(prof),
                );
            }
            UserChangeOperation::CreateTheoryAdapter { draft, .. } => {
                store(
                    out,
                    "TheoryAdapter",
                    SemanticPayload::TheoryAdapter(TheoryAdapter {
                        draft: draft.clone(),
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditTheoryAdapter { changes, .. } => {
                expect_kind(out, "TheoryAdapter")?;
                let mut adapter: TheoryAdapter =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.label {
                    adapter.draft.label = v.clone();
                }
                if let Some(v) = &changes.symbol_map {
                    adapter.draft.symbol_map = v.clone();
                }
                if let Some(v) = &changes.assumption_map {
                    adapter.draft.assumption_map = v.clone();
                }
                if let Some(v) = &changes.required_guards {
                    adapter.draft.required_guards = v.clone();
                }
                if let Some(v) = &changes.inverse_guards {
                    adapter.draft.inverse_guards = v.clone();
                }
                if let Some(v) = &changes.preserved_properties {
                    adapter.draft.preserved_properties = v.clone();
                }
                if let Some(v) = &changes.lost_information {
                    adapter.draft.lost_information = v.clone();
                }
                if let Some(v) = &changes.exceptions {
                    adapter.draft.exceptions = v.clone();
                }
                if let Some(v) = &changes.evidence_refs {
                    adapter.draft.evidence_refs = v.clone();
                }
                changes.plain_note.apply_to(&mut adapter.draft.plain_note);
                adapter.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(
                    out,
                    "TheoryAdapter",
                    SemanticPayload::TheoryAdapter(adapter),
                );
            }
            UserChangeOperation::CreateInference { draft, .. } => {
                store(
                    out,
                    "Inference",
                    SemanticPayload::Inference(InferenceRecord {
                        draft: draft.clone(),
                        certification_status: InferenceCertificationStatus::Candidate,
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditInference { changes, .. } => {
                expect_kind(out, "Inference")?;
                let mut inf: InferenceRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(level) = changes.level {
                    inf.draft.level = level;
                }
                if let Some(label) = &changes.operator_label {
                    inf.draft.operator_label = label.clone();
                }
                changes.macro_ref.apply_to(&mut inf.draft.macro_ref);
                changes
                    .witness_transition
                    .apply_to(&mut inf.draft.witness_transition);
                if let Some(v) = &changes.expands_to {
                    inf.draft.expands_to = v.clone();
                }
                if let Some(v) = &changes.evidence_refs {
                    inf.draft.evidence_refs = v.clone();
                }
                changes.plain_note.apply_to(&mut inf.draft.plain_note);
                inf.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(out, "Inference", SemanticPayload::Inference(inf));
            }
            UserChangeOperation::CreateTransport { draft, .. } => {
                store(
                    out,
                    "Transport",
                    SemanticPayload::Transport(TransportRecord {
                        draft: draft.clone(),
                        verification_status: TransportVerificationStatus::UnverifiedCandidate,
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditTransport { changes, .. } => {
                expect_kind(out, "Transport")?;
                let mut tr: TransportRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.label {
                    tr.draft.label = v.clone();
                }
                if let Some(v) = &changes.forward_map {
                    tr.draft.forward_map = v.clone();
                }
                changes.reverse_map.apply_to(&mut tr.draft.reverse_map);
                changes.source_schema.apply_to(&mut tr.draft.source_schema);
                changes.target_schema.apply_to(&mut tr.draft.target_schema);
                if let Some(v) = &changes.preconditions {
                    tr.draft.preconditions = v.clone();
                }
                if let Some(v) = &changes.preserved_invariants {
                    tr.draft.preserved_invariants = v.clone();
                }
                if let Some(v) = &changes.lost_information {
                    tr.draft.lost_information = v.clone();
                }
                if let Some(v) = &changes.exclusions {
                    tr.draft.exclusions = v.clone();
                }
                if let Some(v) = &changes.rebuild_evidence_refs {
                    tr.draft.rebuild_evidence_refs = v.clone();
                }
                if let Some(v) = &changes.reverse_evidence_refs {
                    tr.draft.reverse_evidence_refs = v.clone();
                }
                if let Some(v) = &changes.witness_transitions {
                    tr.draft.witness_transitions = v.clone();
                }
                changes.plain_note.apply_to(&mut tr.draft.plain_note);
                tr.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(out, "Transport", SemanticPayload::Transport(tr));
            }
            UserChangeOperation::CreateMacro { draft, .. } => {
                store(
                    out,
                    "Macro",
                    SemanticPayload::Macro(MacroRecord {
                        draft: draft.clone(),
                        validity: MacroValidity::Unverified,
                        trust: semantic_trust(AlignmentStatus::Unmatched, actor),
                    }),
                );
            }
            UserChangeOperation::EditMacro { changes, .. } => {
                expect_kind(out, "Macro")?;
                let mut mac: MacroRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                if let Some(v) = &changes.label {
                    mac.draft.label = v.clone();
                }
                changes.declaration.apply_to(&mut mac.draft.declaration);
                changes
                    .method_pattern
                    .apply_to(&mut mac.draft.method_pattern);
                if let Some(v) = &changes.expansion_refs {
                    mac.draft.expansion_refs = v.clone();
                }
                changes
                    .trust_boundary_note
                    .apply_to(&mut mac.draft.trust_boundary_note);
                if let Some(v) = &changes.trigger_cues {
                    mac.draft.trigger_cues = v.clone();
                }
                if let Some(v) = changes.scope {
                    mac.draft.scope = v;
                }
                changes.value_notes.apply_to(&mut mac.draft.value_notes);
                if let Some(v) = &changes.evidence_refs {
                    mac.draft.evidence_refs = v.clone();
                }
                mac.trust = semantic_trust(AlignmentStatus::Unmatched, actor);
                store(out, "Macro", SemanticPayload::Macro(mac));
            }
            UserChangeOperation::SetAlignmentReview { status, note, .. } => {
                expect_kind(out, "Alignment")?;
                if !status.user_reviewable() {
                    return Err(fail(
                        &id,
                        "forbidden_alignment_status",
                        "formally_related 本期不开放；rejected / superseded 由系统设置",
                    ));
                }
                let mut a: Alignment = semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                a.draft.status = *status;
                a.reviewed = Some(ReviewMark {
                    by: actor.to_string(),
                    note: note.clone(),
                });
                let mut trust = semantic_trust(status.trust_axis(), actor);
                // Keep the original proposer visible next to the reviewer.
                if let Ok(old) =
                    serde_json::from_value::<TrustRecord>(out.payload["payload"]["trust"].clone())
                {
                    let mut reviewers = old.reviewers().to_vec();
                    if !reviewers.contains(actor) {
                        reviewers.push(actor.clone());
                    }
                    trust = TrustRecord::new(
                        old.provenance(),
                        old.parse(),
                        old.segmentation(),
                        old.typing(),
                        old.proof(),
                        status.trust_axis(),
                        old.curation(),
                        old.confidence(),
                        old.evidence().to_vec(),
                        reviewers,
                    );
                }
                a.trust = trust;
                store(out, "Alignment", SemanticPayload::Alignment(a));
            }
            UserChangeOperation::SetRepresentationBindingReview { status, note, .. } => {
                expect_kind(out, "RepresentationBinding")?;
                if !status.user_reviewable() {
                    return Err(fail(
                        &id,
                        "forbidden_alignment_status",
                        "formally_related 本期不开放；rejected / superseded 由系统设置",
                    ));
                }
                let mut b: RepresentationBinding =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                b.draft.status = *status;
                b.reviewed = Some(ReviewMark {
                    by: actor.to_string(),
                    note: note.clone(),
                });
                let mut trust = semantic_trust(status.trust_axis(), actor);
                if let Ok(old) =
                    serde_json::from_value::<TrustRecord>(out.payload["payload"]["trust"].clone())
                {
                    let mut reviewers = old.reviewers().to_vec();
                    if !reviewers.contains(actor) {
                        reviewers.push(actor.clone());
                    }
                    trust = TrustRecord::new(
                        old.provenance(),
                        old.parse(),
                        old.segmentation(),
                        old.typing(),
                        old.proof(),
                        status.trust_axis(),
                        old.curation(),
                        old.confidence(),
                        old.evidence().to_vec(),
                        reviewers,
                    );
                }
                b.trust = trust;
                store(
                    out,
                    "RepresentationBinding",
                    SemanticPayload::RepresentationBinding(b),
                );
            }
            UserChangeOperation::SetDebtSettlement {
                settlement, note, ..
            } => {
                expect_kind(out, "Debt")?;
                let mut debt: DebtRecord =
                    semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                let from = debt.draft.status;
                let to = match settlement {
                    DebtSettlement::Paid if from == DebtStatus::ClaimedPaid => DebtStatus::Paid,
                    DebtSettlement::Waived
                        if from.is_outstanding()
                            && note.as_deref().is_some_and(|n| !n.trim().is_empty()) =>
                    {
                        DebtStatus::Waived
                    }
                    DebtSettlement::Open if from != DebtStatus::Obsolete => DebtStatus::Open,
                    _ => {
                        return Err(fail(
                            &id,
                            "forbidden_debt_status",
                            "只能把「待确认已还」确认为已还清；豁免需要理由；已失效的账不能重开",
                        ));
                    }
                };
                debt.draft.status = to;
                debt.settled = Some(ReviewMark {
                    by: actor.to_string(),
                    note: note.clone(),
                });
                store(out, "Debt", SemanticPayload::Debt(debt));
            }
            UserChangeOperation::RecordMathlibBaseline { outcome, .. } => {
                if !matches!(out.kind.as_str(), "SemanticEntity" | "RepresentationCore") {
                    return Err(fail(
                        &id,
                        "invalid_reference_kind",
                        "目标不是 SemanticEntity 或 RepresentationCore",
                    ));
                }
                if outcome.status == BaselineStatus::Unchecked {
                    return Err(fail(
                        &id,
                        "invalid_arg",
                        "核对结果只能是 confirmed 或 not_found",
                    ));
                }
                if out.kind == "RepresentationCore" {
                    let mut core: RepresentationCore =
                        semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                    let Some(baseline) = core
                        .draft
                        .mathlib_baseline
                        .as_mut()
                        .filter(|b| b.decl.is_some())
                    else {
                        return Err(fail(
                            &id,
                            "missing_required_field",
                            "该表示核没有写 mathlib 名称",
                        ));
                    };
                    baseline.status = outcome.status;
                    baseline.checked = Some(outcome.check.clone());
                    if outcome.status == BaselineStatus::Confirmed && outcome.check.module.is_some()
                    {
                        baseline.module = outcome.check.module.clone();
                    }
                    store(
                        out,
                        "RepresentationCore",
                        SemanticPayload::RepresentationCore(core),
                    );
                } else {
                    let mut entity: SemanticEntity =
                        semantic(out).map_err(|e| fail(&id, "invalid_object", e))?;
                    let Some(baseline) = entity
                        .draft
                        .mathlib_baseline
                        .as_mut()
                        .filter(|b| b.decl.is_some())
                    else {
                        return Err(fail(
                            &id,
                            "missing_required_field",
                            "该共享对象没有写 mathlib 名称",
                        ));
                    };
                    baseline.status = outcome.status;
                    baseline.checked = Some(outcome.check.clone());
                    if outcome.status == BaselineStatus::Confirmed && outcome.check.module.is_some()
                    {
                        baseline.module = outcome.check.module.clone();
                    }
                    store(
                        out,
                        "SemanticEntity",
                        SemanticPayload::SemanticEntity(entity),
                    );
                }
            }
            _ => unreachable!("only semantic operations reach apply"),
        }
        Ok(())
    })();
    Some(result)
}

/// Write order inside one patch (contract S7 & S14): scopes, then shared
/// objects and representation cores (theories first, then by reference depth),
/// alignments and representation bindings, debts.
pub fn write_rank(final_map: &BTreeMap<String, MapEditObject>, o: &MapEditObject) -> (u8, usize) {
    match o.kind.as_str() {
        "DialectScope" => {
            let mut depth = 0usize;
            let mut seen = BTreeSet::from([o.object_id.clone()]);
            let mut current = o.payload["payload"]["parent_scope"]
                .as_str()
                .map(str::to_owned);
            while let Some(pid) = current {
                if depth >= 64 || !seen.insert(pid.clone()) {
                    break;
                }
                depth += 1;
                current = final_map
                    .get(&pid)
                    .and_then(|parent| parent.payload["payload"]["parent_scope"].as_str())
                    .map(str::to_owned);
            }
            (3, depth)
        }
        "SemanticEntity" | "RepresentationCore" => {
            let mut depth = 0;
            let mut seen = BTreeSet::from([o.object_id.clone()]);
            let mut frontier = entity_dependencies(o);
            while !frontier.is_empty() && depth < 64 {
                depth += 1;
                frontier = frontier
                    .into_iter()
                    .filter(|id| seen.insert(id.clone()))
                    .filter_map(|id| final_map.get(&id))
                    .flat_map(entity_dependencies)
                    .collect();
            }
            (4, depth)
        }
        "OperationalProfile" | "TheoryAdapter" => (5, 0),
        "ProofContext" | "ExpressionCandidate" | "ProofState" | "ProofTransition" => {
            let mut depth = 0;
            let mut seen = BTreeSet::from([o.object_id.clone()]);
            let mut frontier = proof_local_dependencies(o);
            while !frontier.is_empty() && depth < 64 {
                depth += 1;
                frontier = frontier
                    .into_iter()
                    .filter(|id| seen.insert(id.clone()))
                    .filter_map(|id| final_map.get(&id))
                    .flat_map(proof_local_dependencies)
                    .collect();
            }
            (6, depth)
        }
        "Alignment" | "RepresentationBinding" => (7, 0),
        "Transport" => (7, 1),
        "Macro" => (7, 2),
        "Inference" => {
            let mut depth = 0;
            let mut seen = BTreeSet::from([o.object_id.clone()]);
            let mut frontier = strings(&o.payload["payload"]["expands_to"]);
            while !frontier.is_empty() && depth < 64 {
                depth += 1;
                frontier = frontier
                    .into_iter()
                    .filter(|id| seen.insert(id.clone()))
                    .filter_map(|id| final_map.get(&id))
                    .flat_map(|inf| strings(&inf.payload["payload"]["expands_to"]))
                    .collect();
            }
            (8, depth)
        }
        "Evidence" => (9, 0),
        "Debt" => (10, 0),
        _ => (11, 0),
    }
}

fn proof_local_dependencies(o: &MapEditObject) -> Vec<String> {
    let p = &o.payload["payload"];
    let mut out = Vec::new();
    match o.kind.as_str() {
        "ProofContext" => {
            out.extend(p["parent_context"].as_str().map(str::to_owned));
            for a in p["introduced_assumptions"].as_array().into_iter().flatten() {
                out.extend(a["expression"].as_str().map(str::to_owned));
            }
        }
        "ExpressionCandidate" => {
            out.extend(p["proof_context"].as_str().map(str::to_owned));
        }
        "ProofState" => {
            out.extend(p["context"].as_str().map(str::to_owned));
            out.extend(strings(&p["goals"]));
        }
        "ProofTransition" => {
            out.extend(strings(&p["input_states"]));
            out.extend(strings(&p["output_states"]));
        }
        _ => {}
    }
    out
}

fn entity_dependencies(o: &MapEditObject) -> Vec<String> {
    let p = &o.payload["payload"];
    let mut out: Vec<String> = p["home_theory"]
        .as_str()
        .map(str::to_owned)
        .into_iter()
        .collect();
    for key in [
        "declaration",
        "problem_schema",
        "mathematical_object",
        "proof",
        "method_pattern",
    ] {
        out.extend(strings(&p[key]["uses_entities"]));
    }
    out.extend(strings(&p["uses_entities"]));
    out.extend(p["declaration"]["concept"].as_str().map(str::to_owned));
    out.extend(
        p["mathematical_object"]["concept"]
            .as_str()
            .map(str::to_owned),
    );
    out.extend(
        p["mathematical_object"]["defining_declaration"]
            .as_str()
            .map(str::to_owned),
    );
    out.extend(p["proof"]["target_declaration"].as_str().map(str::to_owned));
    out.extend(p["proof"]["root_state"].as_str().map(str::to_owned));
    out.extend(strings(&p["proof"]["transition_refs"]));
    out.extend(strings(&p["proof"]["terminal_state_refs"]));
    out.extend(strings(&p["proof"]["method_patterns_used"]));
    out.extend(strings(&p["method_pattern"]["instance_refs"]));
    out.extend(strings(&p["method_pattern"]["uses_representations"]));
    out.extend(p["represented_object"].as_str().map(str::to_owned));
    out
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Typed references of a semantic object: `(target id, role)`. The role
/// decides the expected kind (see [`expected_kinds`]).
pub fn references(o: &MapEditObject) -> Vec<(String, String)> {
    let p = &o.payload["payload"];
    let mut out = Vec::new();
    let mut add = |v: &Value, role: &str| {
        if let Some(id) = v.as_str() {
            out.push((id.to_owned(), role.to_owned()));
        }
    };
    let text_spans = |v: &Value, out: &mut Vec<(String, String)>| {
        for id in strings(&v["evidence_spans"]) {
            out.push((id, "wording_span".into()));
        }
    };
    match o.kind.as_str() {
        "SemanticEntity" => {
            add(&p["home_theory"], "home_theory");
            for key in [
                "declaration",
                "problem_schema",
                "mathematical_object",
                "proof",
                "method_pattern",
            ] {
                for v in p[key]["uses_entities"].as_array().into_iter().flatten() {
                    add(v, "uses_entity");
                }
            }
            add(&p["declaration"]["concept"], "concept");
            add(&p["mathematical_object"]["concept"], "concept");
            add(
                &p["mathematical_object"]["defining_declaration"],
                "defining_declaration",
            );
            add(&p["proof"]["target_declaration"], "target_declaration");
            add(&p["proof"]["root_state"], "proof_state");
            for v in p["proof"]["transition_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "proof_transition");
            }
            for v in p["proof"]["terminal_state_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "proof_state");
            }
            for v in p["proof"]["method_patterns_used"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "method_pattern_used");
            }
            for v in p["proof"]["formal_evidence_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "evidence_ref");
            }
            for v in p["proof"]["inference_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "inference");
            }
            for v in p["method_pattern"]["instance_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "method_instance");
            }
            for v in p["method_pattern"]["uses_representations"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "representation_target");
            }
            for v in p["method_pattern"]["macro_refs"]
                .as_array()
                .into_iter()
                .flatten()
            {
                add(v, "macro");
            }
            let mut texts = vec![];
            for key in ["statement", "definiens"] {
                texts.push(p["declaration"][key].clone());
            }
            texts.push(p["problem_schema"]["task"].clone());
            texts.push(p["mathematical_object"]["canonical_type"].clone());
            texts.extend(
                p["mathematical_object"]["defining_properties"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            texts.extend(
                p["proof"]["required_assumptions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            texts.push(p["method_pattern"]["input_contract"].clone());
            texts.push(p["method_pattern"]["output_contract"].clone());
            texts.extend(
                p["method_pattern"]["trigger_cues"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            for (section, field) in [
                (&p["proof"], "outline_steps"),
                (&p["method_pattern"], "skeleton_steps"),
            ] {
                for step in section[field].as_array().into_iter().flatten() {
                    texts.push(step["summary"].clone());
                    for v in step["evidence_spans"].as_array().into_iter().flatten() {
                        add(v, "evidence_span");
                    }
                }
            }
            for g in p["method_pattern"]["applicability_guards"]
                .as_array()
                .into_iter()
                .flatten()
            {
                texts.push(g["predicate"].clone());
                for v in g["evidence_spans"].as_array().into_iter().flatten() {
                    add(v, "evidence_span");
                }
            }
            for key in [
                "declaration",
                "problem_schema",
                "mathematical_object",
                "method_pattern",
            ] {
                for ex in p[key]["exclusions"].as_array().into_iter().flatten() {
                    texts.push(ex["case"].clone());
                    for v in ex["evidence_spans"].as_array().into_iter().flatten() {
                        add(v, "evidence_span");
                    }
                    for v in ex["evidence_refs"].as_array().into_iter().flatten() {
                        add(v, "evidence_ref");
                    }
                }
            }
            for key in ["declaration", "problem_schema"] {
                texts.extend(
                    p[key]["assumptions"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                );
                for g in p[key]["guards"].as_array().into_iter().flatten() {
                    texts.push(g["predicate"].clone());
                    for v in g["evidence_spans"].as_array().into_iter().flatten() {
                        add(v, "evidence_span");
                    }
                }
                for b in p[key]["branches"].as_array().into_iter().flatten() {
                    texts.push(b["conclusion"].clone());
                    texts.push(b["task"].clone());
                    texts.extend(b["assumptions"].as_array().cloned().unwrap_or_default());
                    texts.extend(b["constraints"].as_array().cloned().unwrap_or_default());
                    for v in b["evidence_spans"].as_array().into_iter().flatten() {
                        add(v, "evidence_span");
                    }
                }
            }
            texts.extend(p["conventions"].as_array().cloned().unwrap_or_default());
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "Alignment" => {
            if p["source"].is_string() {
                add(&p["source"], "alignment_source");
            } else if p["source"].is_object() {
                add(&p["source"]["dialect_scope"], "dialect_scope");
            }
            add(&p["target"], "alignment_target");
            add(&p["target_context"], "target_context");
            add(&p["theory_adapter"], "theory_adapter");
            add(&p["source_context"]["dialect_scope"], "dialect_scope");
            add(&p["source_context"]["home_theory"], "home_theory");
            for v in p["required_assumptions"].as_array().into_iter().flatten() {
                add(&v["debt"], "required_debt");
            }
            for v in p["lost_information"].as_array().into_iter().flatten() {
                add(&v["see_also"], "see_also");
            }
            for v in p["evidence_spans"].as_array().into_iter().flatten() {
                add(v, "evidence_span");
            }
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
        }
        "Debt" => {
            add(&p["attached_to"], "attached_to");
            for v in p["evidence_spans"].as_array().into_iter().flatten() {
                add(v, "evidence_span");
            }
            for v in p["paid_by"].as_array().into_iter().flatten() {
                add(&v["ref"], "paid_by");
            }
        }
        "DialectScope" => {
            add(&p["anchor_unit"], "anchor_unit");
            add(&p["introduced_by_unit"], "introduced_by_unit");
            add(&p["parent_scope"], "parent_scope");
            for c in p["conventions"].as_array().into_iter().flatten() {
                for v in c["evidence_spans"].as_array().into_iter().flatten() {
                    add(v, "evidence_span");
                }
            }
            let mut texts = Vec::new();
            for sym in p["local_symbols"].as_array().into_iter().flatten() {
                texts.push(sym["domain"].clone());
                add(&sym["introduced_at"], "evidence_span");
                for v in sym["local_type_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    add(v, "expression_candidate");
                }
                for v in sym["evidence_spans"].as_array().into_iter().flatten() {
                    add(v, "evidence_span");
                }
            }
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "RepresentationCore" => {
            add(&p["home_theory"], "home_theory");
            add(&p["represented_object"], "represented_object");
            add(&p["default_profile"], "operational_profile");
            for v in p["uses_entities"].as_array().into_iter().flatten() {
                add(v, "uses_entity");
            }
            let mut texts = vec![p["carrier"].clone()];
            for op in p["operations"].as_array().into_iter().flatten() {
                texts.push(op["signature"].clone());
            }
            texts.extend(
                p["invariants_and_domain"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            texts.extend(p["conventions"].as_array().cloned().unwrap_or_default());
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "RepresentationBinding" => {
            add(&p["dialect_scope"], "dialect_scope");
            add(&p["representation"], "representation_target");
            add(&p["theory_adapter"], "theory_adapter");
            add(&p["operational_profile"], "operational_profile");
            for v in p["lost_information"].as_array().into_iter().flatten() {
                add(&v["see_also"], "see_also");
            }
            for v in p["evidence_spans"].as_array().into_iter().flatten() {
                add(v, "evidence_span");
            }
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
            let mut texts = Vec::new();
            for entry in p["symbol_map"].as_array().into_iter().flatten() {
                texts.push(entry["target_expr"].clone());
            }
            texts.extend(
                p["index_and_domain_adaptations"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "ProofContext" => {
            add(&p["parent_context"], "proof_context");
            add(&p["dialect_scope"], "dialect_scope");
            add(&p["representation_binding"], "representation_binding");
            let mut texts = Vec::new();
            for a in p["introduced_assumptions"].as_array().into_iter().flatten() {
                texts.push(a["surface_statement"].clone());
                add(&a["expression"], "expression_candidate");
                for v in a["evidence_refs"].as_array().into_iter().flatten() {
                    add(v, "evidence_ref");
                }
            }
            for d in p["discharged_assumptions"].as_array().into_iter().flatten() {
                add(&d["proof_context"], "proof_context");
            }
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "ProofState" => {
            add(&p["context"], "proof_context");
            for v in p["goals"].as_array().into_iter().flatten() {
                add(v, "expression_candidate");
            }
            add(&p["representation_binding"], "representation_binding");
            add(&p["source_unit"], "source_unit");
        }
        "ProofTransition" => {
            for v in p["input_states"].as_array().into_iter().flatten() {
                add(v, "proof_state");
            }
            for v in p["output_states"].as_array().into_iter().flatten() {
                add(v, "proof_state");
            }
            for a in p["used_assumptions"].as_array().into_iter().flatten() {
                add(&a["proof_context"], "proof_context");
            }
            for a in p["discharges_assumptions"].as_array().into_iter().flatten() {
                add(&a["proof_context"], "proof_context");
            }
            for v in p["used_entities"].as_array().into_iter().flatten() {
                add(v, "uses_entity");
            }
            add(&p["source_unit"], "source_unit");
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
            if let Some(tr_ref) = p["transport_ref"].as_object() {
                if let Some(t) = tr_ref.get("transport") {
                    add(t, "transport");
                }
                if let Some(rt) = tr_ref.get("reverse_transport") {
                    add(rt, "transport");
                }
            }
        }
        "ExpressionCandidate" => {
            add(&p["dialect_scope"], "dialect_scope");
            add(&p["proof_context"], "proof_context");
            for v in p["source_spans"].as_array().into_iter().flatten() {
                add(v, "evidence_span");
            }
        }
        "Evidence" => {
            for v in p["supports"].as_array().into_iter().flatten() {
                add(v, "evidence_supports");
            }
            for v in p["source_spans"].as_array().into_iter().flatten() {
                add(v, "evidence_span");
            }
        }
        "OperationalProfile" => {
            add(&p["representation_core"], "representation_target");
        }
        "TheoryAdapter" => {
            add(&p["source"], "adapter_source");
            add(&p["target_theory"], "home_theory");
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "adapter_evidence_ref");
            }
            for v in p["lost_information"].as_array().into_iter().flatten() {
                add(&v["see_also"], "see_also");
            }
            let mut texts = Vec::new();
            for entry in p["symbol_map"].as_array().into_iter().flatten() {
                texts.push(entry["target_expr"].clone());
            }
            for key in ["required_guards", "inverse_guards"] {
                for g in p[key].as_array().into_iter().flatten() {
                    texts.push(g["predicate"].clone());
                    for v in g["evidence_spans"].as_array().into_iter().flatten() {
                        add(v, "evidence_span");
                    }
                }
            }
            for ex in p["exceptions"].as_array().into_iter().flatten() {
                texts.push(ex["case"].clone());
            }
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "Inference" => {
            add(&p["representation"], "representation_target");
            add(&p["conclusion"], "proof_state");
            for v in p["premises"].as_array().into_iter().flatten() {
                add(v, "proof_state");
            }
            add(&p["macro_ref"], "macro");
            add(&p["witness_transition"], "proof_transition");
            for v in p["expands_to"].as_array().into_iter().flatten() {
                add(v, "inference");
            }
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
        }
        "Transport" => {
            add(&p["source_representation"], "representation_target");
            add(&p["target_representation"], "representation_target");
            for v in p["rebuild_evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
            for v in p["reverse_evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
            for v in p["witness_transitions"].as_array().into_iter().flatten() {
                add(v, "proof_transition");
            }
            for v in p["lost_information"].as_array().into_iter().flatten() {
                add(&v["see_also"], "see_also");
            }
            let mut texts = vec![
                p["forward_map"].clone(),
                p["reverse_map"].clone(),
                p["source_schema"].clone(),
                p["target_schema"].clone(),
            ];
            for g in p["preconditions"].as_array().into_iter().flatten() {
                texts.push(g["predicate"].clone());
                for v in g["evidence_spans"].as_array().into_iter().flatten() {
                    add(v, "evidence_span");
                }
            }
            for ex in p["exclusions"].as_array().into_iter().flatten() {
                texts.push(ex["case"].clone());
                for v in ex["evidence_spans"].as_array().into_iter().flatten() {
                    add(v, "evidence_span");
                }
                for v in ex["evidence_refs"].as_array().into_iter().flatten() {
                    add(v, "evidence_ref");
                }
            }
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        "Macro" => {
            add(&p["declaration"], "defining_declaration");
            add(&p["method_pattern"], "method_pattern_used");
            for entry in p["expansion_refs"].as_array().into_iter().flatten() {
                let role = match entry["kind"].as_str() {
                    Some("proof_transition") => "proof_transition",
                    Some("inference") => "inference",
                    Some("transport") => "transport",
                    Some("evidence") => "evidence_ref",
                    _ => continue,
                };
                add(&entry["id"], role);
            }
            for v in p["evidence_refs"].as_array().into_iter().flatten() {
                add(v, "evidence_ref");
            }
            let mut texts = vec![p["contract"].clone()];
            texts.extend(p["trigger_cues"].as_array().cloned().unwrap_or_default());
            for t in &texts {
                text_spans(t, &mut out);
            }
        }
        _ => {}
    }
    out
}

/// Expected target kinds of a semantic reference role; empty = any live
/// object.
pub fn expected_kinds(role: &str) -> &'static [&'static str] {
    match role {
        "home_theory"
        | "uses_entity"
        | "concept"
        | "defining_declaration"
        | "target_declaration"
        | "method_pattern_used"
        | "represented_object"
        | "alignment_target"
        | "target_context" => &["SemanticEntity"],
        "method_instance" => &["SemanticEntity", "SourceSemanticUnit"],
        "representation_target" => &["RepresentationCore"],
        "representation_binding" => &["RepresentationBinding"],
        "proof_context" => &["ProofContext"],
        "proof_state" => &["ProofState"],
        "proof_transition" => &["ProofTransition"],
        "expression_candidate" => &["ExpressionCandidate"],
        "evidence_ref" => &["Evidence"],
        "adapter_evidence_ref" => &["Evidence", "SourceSpan"],
        "operational_profile" => &["OperationalProfile"],
        "theory_adapter" => &["TheoryAdapter"],
        "inference" => &["Inference"],
        "transport" => &["Transport"],
        "macro" => &["Macro"],
        "adapter_source" => &["DialectScope", "SemanticEntity"],
        "evidence_supports" => &[
            "SemanticEntity",
            "Alignment",
            "RepresentationBinding",
            "ProofTransition",
            "TheoryAdapter",
            "Inference",
            "Transport",
            "Macro",
            "Debt",
        ],
        "alignment_source" => &[
            "SourceSemanticUnit",
            "ExpressionCandidate",
            "SemanticEntity",
        ],
        "anchor_unit" | "introduced_by_unit" | "source_unit" => &["SourceSemanticUnit"],
        "wording_span" | "evidence_span" => &["SourceSpan"],
        "dialect_scope" | "parent_scope" => &["DialectScope"],
        "required_debt" => &["Debt"],
        "attached_to" => &[
            "Alignment",
            "SemanticEntity",
            "RepresentationCore",
            "RepresentationBinding",
            "ProofContext",
            "ProofState",
            "ProofTransition",
            "ExpressionCandidate",
            "Evidence",
            "TheoryAdapter",
            "OperationalProfile",
            "Inference",
            "Transport",
            "Macro",
            "SourceSemanticUnit",
        ],
        _ => &[],
    }
}

fn semantic_kind_of(o: &MapEditObject) -> Option<&str> {
    (o.kind == "SemanticEntity")
        .then(|| o.payload["payload"]["semantic_kind"].as_str())
        .flatten()
}

fn blank(v: &Value) -> bool {
    v.as_str().is_none_or(|s| s.trim().is_empty())
}

fn entity_branch_ids(entity: &MapEditObject) -> BTreeSet<String> {
    let p = &entity.payload["payload"];
    let mut out = BTreeSet::new();
    for key in ["declaration", "problem_schema"] {
        for b in p[key]["branches"].as_array().into_iter().flatten() {
            if let Some(id) = b["branch_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.insert(id.to_owned());
            }
        }
    }
    out
}

fn validate_guards(
    id: &str,
    guards: &Value,
    field_name: &str,
    out: &mut Vec<ImpactDiagnostic>,
) -> BTreeSet<String> {
    let mut guard_ids = BTreeSet::new();
    for g in guards.as_array().into_iter().flatten() {
        let Some(gid) = g["guard_id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            out.push(fail(
                id,
                "missing_required_field",
                format!("{field_name}[].guard_id 不能为空"),
            ));
            continue;
        };
        if !guard_ids.insert(gid.to_owned()) {
            out.push(fail(
                id,
                "duplicate_guard_id",
                format!("重复的 guard_id：{gid}"),
            ));
        }
        if blank(&g["predicate"]["text"]) {
            out.push(fail(
                id,
                "missing_required_field",
                format!("guard {gid} 缺少 predicate.text"),
            ));
        }
    }
    guard_ids
}

fn validate_exclusions(id: &str, exclusions: &Value, out: &mut Vec<ImpactDiagnostic>) {
    for ex in exclusions.as_array().into_iter().flatten() {
        if blank(&ex["case"]["text"]) || blank(&ex["reason"]) {
            out.push(fail(
                id,
                "missing_required_field",
                "exclusions 每项必须同时填写 case.text 与 reason",
            ));
        }
    }
}

fn validate_outline_steps(
    id: &str,
    steps: &Value,
    field_name: &str,
    out: &mut Vec<ImpactDiagnostic>,
) {
    let mut seen = BTreeSet::new();
    for step in steps.as_array().into_iter().flatten() {
        let Some(sid) = step["step_id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            out.push(fail(
                id,
                "missing_required_field",
                format!("{field_name}[].step_id 不能为空"),
            ));
            continue;
        };
        if !seen.insert(sid.to_owned()) {
            out.push(fail(
                id,
                "duplicate_step_id",
                format!("{field_name} 中存在重复的 step_id：{sid}"),
            ));
        }
        if blank(&step["summary"]["text"]) {
            out.push(fail(
                id,
                "missing_required_field",
                format!("{field_name} 步骤 {sid} 缺少 summary.text"),
            ));
        }
    }
}

fn validate_segmented_body(
    id: &str,
    body: &Value,
    conclusion_key: &str,
    out: &mut Vec<ImpactDiagnostic>,
) {
    let guard_ids = validate_guards(id, &body["guards"], "guards", out);
    let mut branch_ids = BTreeSet::new();
    for b in body["branches"].as_array().into_iter().flatten() {
        let Some(bid) = b["branch_id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            out.push(fail(
                id,
                "missing_required_field",
                "branches[].branch_id 不能为空",
            ));
            continue;
        };
        if !branch_ids.insert(bid.to_owned()) {
            out.push(fail(
                id,
                "duplicate_branch_id",
                format!("重复的 branch_id：{bid}"),
            ));
        }
        if blank(&b[conclusion_key]["text"]) {
            out.push(fail(
                id,
                "missing_required_field",
                format!("branch {bid} 缺少 {conclusion_key}.text"),
            ));
        }
        let mut seen_guards = BTreeSet::new();
        for gref in b["guards"].as_array().into_iter().flatten() {
            let Some(gid) = gref.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                out.push(fail(
                    id,
                    "invalid_guard_ref",
                    format!("branch {bid} 含有空的 guard 引用"),
                ));
                continue;
            };
            if !guard_ids.contains(gid) {
                out.push(fail(
                    id,
                    "invalid_guard_ref",
                    format!("branch {bid} 引用了不存在的 guard_id：{gid}"),
                ));
            } else if !seen_guards.insert(gid) {
                out.push(fail(
                    id,
                    "invalid_guard_ref",
                    format!("branch {bid} 重复引用了同一个 guard_id：{gid}"),
                ));
            }
        }
    }
    validate_exclusions(id, &body["exclusions"], out);
}

/// Deterministic final-graph checks of active semantic objects (S5.1 & S14).
/// Reference liveness and kinds are checked by
/// [`crate::source_integrity::validate_live_references`].
pub fn graph_diagnostics(final_map: &BTreeMap<String, MapEditObject>) -> Vec<ImpactDiagnostic> {
    let mut out = vec![];
    for o in final_map
        .values()
        .filter(|o| active(o) && is_semantic_kind(&o.kind))
    {
        let id = o.object_id.as_str();
        let p = &o.payload["payload"];
        let missing = |what: &str| {
            fail(
                id,
                "missing_required_field",
                format!("缺少必填字段：{what}"),
            )
        };
        // Theory-typed references.
        for (target, role) in references(o) {
            if matches!(role.as_str(), "home_theory" | "target_context")
                && final_map
                    .get(&target)
                    .filter(|t| active(t))
                    .and_then(semantic_kind_of)
                    .is_some_and(|k| k != "theory")
            {
                out.push(fail(
                    id,
                    "invalid_reference_kind",
                    format!("{role} 必须指向 semantic_kind = theory 的共享对象"),
                ));
            }
        }
        match o.kind.as_str() {
            "SemanticEntity" => {
                if p["preferred_labels"]
                    .as_array()
                    .is_none_or(|v| v.is_empty() || v.iter().any(|l| blank(&l["label"])))
                {
                    out.push(missing("preferred_labels"));
                }
                let kind = p["semantic_kind"].as_str().unwrap_or_default();
                if kind == "theory" && !p["home_theory"].is_null() {
                    out.push(fail(
                        id,
                        "invalid_arg",
                        "理论本身不能设置 home_theory（理论保持扁平，不建父子树）",
                    ));
                }
                if kind != "theory" && p["home_theory"].is_null() {
                    out.push(missing("home_theory（除 theory 外都要挂在一个理论下）"));
                }
                if p["aliases"]
                    .as_array()
                    .is_some_and(|aliases| aliases.iter().any(blank))
                {
                    out.push(fail(id, "invalid_arg", "aliases 不能包含空字符串"));
                }
                match kind {
                    "declaration" => {
                        let d = &p["declaration"];
                        if d.is_null() {
                            out.push(missing("declaration"));
                        } else {
                            let has_branches =
                                d["branches"].as_array().is_some_and(|b| !b.is_empty());
                            if d["declaration_kind"] == "definition" {
                                if d["definiens"].is_null() || blank(&d["definiens"]["text"]) {
                                    out.push(missing("declaration.definiens（definition）"));
                                }
                            } else if (d["statement"].is_null() || blank(&d["statement"]["text"]))
                                && !has_branches
                            {
                                out.push(missing("declaration.statement（或非空 branches）"));
                            } else if !d["statement"].is_null() && blank(&d["statement"]["text"]) {
                                out.push(missing("declaration.statement.text"));
                            }
                            validate_segmented_body(id, d, "conclusion", &mut out);
                        }
                    }
                    "problem_schema" => {
                        let ps = &p["problem_schema"];
                        if ps.is_null() {
                            out.push(missing("problem_schema"));
                        } else {
                            let has_branches =
                                ps["branches"].as_array().is_some_and(|b| !b.is_empty());
                            if (ps["task"].is_null() || blank(&ps["task"]["text"])) && !has_branches
                            {
                                out.push(missing("problem_schema.task（或非空 branches）"));
                            } else if !ps["task"].is_null() && blank(&ps["task"]["text"]) {
                                out.push(missing("problem_schema.task.text"));
                            }
                            validate_segmented_body(id, ps, "task", &mut out);
                        }
                    }
                    "mathematical_object" => {
                        let mo = &p["mathematical_object"];
                        if mo.is_null() {
                            out.push(missing("mathematical_object"));
                        } else {
                            if blank(&mo["canonical_type"]["text"]) {
                                out.push(missing("mathematical_object.canonical_type.text"));
                            }
                            let props = mo["defining_properties"].as_array();
                            if props
                                .is_some_and(|items| items.iter().any(|item| blank(&item["text"])))
                            {
                                out.push(missing("mathematical_object.defining_properties[].text"));
                            }
                            let has_decl = !blank(&mo["defining_declaration"]);
                            let has_props = props.is_some_and(|items| !items.is_empty());
                            if !has_decl && !has_props {
                                out.push(missing(
                                    "mathematical_object.defining_declaration（或非空 defining_properties）",
                                ));
                            }
                            if let Some(c) = mo["concept"].as_str()
                                && final_map
                                    .get(c)
                                    .filter(|t| active(t))
                                    .and_then(semantic_kind_of)
                                    .is_some_and(|k| k != "concept")
                            {
                                out.push(fail(
                                    id,
                                    "invalid_reference_kind",
                                    "mathematical_object.concept 必须指向概念（concept）",
                                ));
                            }
                            if let Some(decl_id) = mo["defining_declaration"].as_str()
                                && final_map
                                    .get(decl_id)
                                    .filter(|t| active(t))
                                    .and_then(semantic_kind_of)
                                    .is_some_and(|k| k != "declaration")
                            {
                                out.push(fail(
                                    id,
                                    "invalid_reference_kind",
                                    "mathematical_object.defining_declaration 必须指向精确说法（declaration）",
                                ));
                            }
                            validate_exclusions(id, &mo["exclusions"], &mut out);
                        }
                    }
                    "proof" => {
                        let pr = &p["proof"];
                        if pr.is_null() {
                            out.push(missing("proof"));
                        } else {
                            if blank(&pr["target_declaration"]) {
                                out.push(fail(
                                    id,
                                    "missing_target_declaration",
                                    "共享证明（proof）必须指定 target_declaration",
                                ));
                            } else if let Some(tid) = pr["target_declaration"].as_str()
                                && final_map
                                    .get(tid)
                                    .filter(|t| active(t))
                                    .and_then(semantic_kind_of)
                                    .is_some_and(|k| k != "declaration")
                            {
                                out.push(fail(
                                    id,
                                    "invalid_reference_kind",
                                    "proof.target_declaration 必须指向共享精确说法（declaration），不能指向来源单元",
                                ));
                            }
                            if pr["required_assumptions"]
                                .as_array()
                                .is_some_and(|items| items.iter().any(|item| blank(&item["text"])))
                            {
                                out.push(missing("proof.required_assumptions[].text"));
                            }
                            let has_outline = pr["outline_steps"]
                                .as_array()
                                .is_some_and(|items| !items.is_empty());
                            let has_transitions = pr["transition_refs"]
                                .as_array()
                                .is_some_and(|items| !items.is_empty());
                            let has_inferences = pr["inference_refs"]
                                .as_array()
                                .is_some_and(|items| !items.is_empty());
                            if !has_outline && !has_transitions && !has_inferences {
                                out.push(fail(
                                    id,
                                    "empty_outline_steps",
                                    "共享证明（proof）至少需要一条 outline_steps、transition_refs 或 inference_refs",
                                ));
                            } else if has_outline {
                                validate_outline_steps(
                                    id,
                                    &pr["outline_steps"],
                                    "proof.outline_steps",
                                    &mut out,
                                );
                            }
                            let mut seen_transitions = BTreeSet::new();
                            for raw in pr["transition_refs"].as_array().into_iter().flatten() {
                                let Some(tid) =
                                    raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                                else {
                                    out.push(missing("proof.transition_refs[]"));
                                    continue;
                                };
                                if !seen_transitions.insert(tid.to_owned()) {
                                    out.push(fail(
                                        id,
                                        "invalid_arg",
                                        format!("proof.transition_refs 重复引用了：{tid}"),
                                    ));
                                }
                            }
                            let mut seen_terminals = BTreeSet::new();
                            for raw in pr["terminal_state_refs"].as_array().into_iter().flatten() {
                                let Some(sid) =
                                    raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                                else {
                                    out.push(missing("proof.terminal_state_refs[]"));
                                    continue;
                                };
                                if !seen_terminals.insert(sid.to_owned()) {
                                    out.push(fail(
                                        id,
                                        "invalid_arg",
                                        format!("proof.terminal_state_refs 重复引用了：{sid}"),
                                    ));
                                }
                            }
                            for mp_id in pr["method_patterns_used"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                            {
                                if final_map
                                    .get(mp_id)
                                    .filter(|t| active(t))
                                    .and_then(semantic_kind_of)
                                    .is_some_and(|k| k != "method_pattern")
                                {
                                    out.push(fail(
                                        id,
                                        "invalid_reference_kind",
                                        "proof.method_patterns_used 必须指向共享方法模式（method_pattern）",
                                    ));
                                }
                            }
                            let mut seen_infs = BTreeSet::new();
                            for raw in pr["inference_refs"].as_array().into_iter().flatten() {
                                if let Some(iid) = raw.as_str()
                                    && !seen_infs.insert(iid)
                                {
                                    out.push(fail(
                                        id,
                                        "invalid_arg",
                                        format!("proof.inference_refs 重复引用了：{iid}"),
                                    ));
                                }
                            }
                        }
                    }
                    "method_pattern" => {
                        let mp = &p["method_pattern"];
                        if mp.is_null() {
                            out.push(missing("method_pattern"));
                        } else {
                            if mp["applicability_guards"]
                                .as_array()
                                .is_none_or(Vec::is_empty)
                            {
                                out.push(fail(
                                    id,
                                    "missing_applicability_guard",
                                    "共享方法模式（method_pattern）必须至少填写一条 applicability_guards，禁止无条件泛化",
                                ));
                            } else {
                                validate_guards(
                                    id,
                                    &mp["applicability_guards"],
                                    "applicability_guards",
                                    &mut out,
                                );
                            }
                            if blank(&mp["input_contract"]["text"]) {
                                out.push(missing("method_pattern.input_contract.text"));
                            }
                            if blank(&mp["output_contract"]["text"]) {
                                out.push(missing("method_pattern.output_contract.text"));
                            }
                            validate_outline_steps(
                                id,
                                &mp["skeleton_steps"],
                                "method_pattern.skeleton_steps",
                                &mut out,
                            );
                            if mp["trigger_cues"]
                                .as_array()
                                .is_some_and(|items| items.iter().any(|item| blank(&item["text"])))
                            {
                                out.push(missing("method_pattern.trigger_cues[].text"));
                            }
                            let mut seen_macros = BTreeSet::new();
                            for raw in mp["macro_refs"].as_array().into_iter().flatten() {
                                if let Some(mid) = raw.as_str()
                                    && !seen_macros.insert(mid)
                                {
                                    out.push(fail(
                                        id,
                                        "invalid_arg",
                                        format!("method_pattern.macro_refs 重复引用了：{mid}"),
                                    ));
                                }
                            }
                            let instances = mp["instance_refs"].as_array();
                            if instances.is_none_or(Vec::is_empty) {
                                out.push(fail(
                                    id,
                                    "missing_instance_refs",
                                    "共享方法模式（method_pattern）至少需要指向 1 条 instance_refs",
                                ));
                            } else {
                                let mut seen = BTreeSet::new();
                                for raw in instances.into_iter().flatten() {
                                    let Some(inst_id) =
                                        raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                                    else {
                                        out.push(missing("method_pattern.instance_refs[]"));
                                        continue;
                                    };
                                    if !seen.insert(inst_id.to_owned()) {
                                        out.push(fail(
                                            id,
                                            "duplicate_instance_ref",
                                            format!("instance_refs 重复引用了：{inst_id}"),
                                        ));
                                        continue;
                                    }
                                    if let Some(target) =
                                        final_map.get(inst_id).filter(|t| active(t))
                                    {
                                        let valid = match target.kind.as_str() {
                                            "SemanticEntity" => {
                                                semantic_kind_of(target) == Some("proof")
                                            }
                                            "SourceSemanticUnit" => matches!(
                                                target.payload["payload"]["kind"].as_str(),
                                                Some("proof" | "solution" | "method")
                                            ),
                                            _ => false,
                                        };
                                        if !valid {
                                            out.push(fail(
                                                id,
                                                "invalid_reference_kind",
                                                "method_pattern.instance_refs 只能指向共享 proof 或来源层的 proof / solution / method 单元",
                                            ));
                                        }
                                    }
                                }
                            }
                            validate_exclusions(id, &mp["exclusions"], &mut out);
                        }
                    }
                    _ => {}
                }
                for body_kind in [
                    "declaration",
                    "problem_schema",
                    "mathematical_object",
                    "proof",
                    "method_pattern",
                ] {
                    if kind != body_kind && !p[body_kind].is_null() {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("{body_kind} 只能出现在 semantic_kind = {body_kind} 上"),
                        ));
                    }
                }
                if let Some(d) = p["declaration"]["concept"].as_str()
                    && final_map
                        .get(d)
                        .filter(|t| active(t))
                        .and_then(semantic_kind_of)
                        .is_some_and(|k| k != "concept")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "declaration.concept 必须指向概念（concept）",
                    ));
                }
            }
            "Alignment" => {
                let has_spans = p["evidence_spans"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
                let has_evs = p["evidence_refs"].as_array().is_some_and(|v| !v.is_empty());
                if !has_spans && !has_evs {
                    out.push(missing(
                        "evidence_spans 或 evidence_refs（每条对齐线至少 1 条原文证据或结构化证据）",
                    ));
                }
                if let Some(src_obj) = p["source"].as_object() {
                    let scope_id = src_obj.get("dialect_scope").and_then(Value::as_str);
                    let sym_id = src_obj
                        .get("symbol_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    match (scope_id, sym_id) {
                        (_, None) => out.push(missing("source.symbol_id")),
                        (Some(ds_id), Some(sid)) => {
                            if let Some(scope) = final_map
                                .get(ds_id)
                                .filter(|o| active(o) && o.kind == "DialectScope")
                                && !scope_symbol_ids(scope).contains(sid)
                            {
                                out.push(fail(
                                    id,
                                    "referenced_local_symbol",
                                    format!(
                                        "对齐源端引用的局部符号 {ds_id}#sym/{sid} 不存在或已被删除"
                                    ),
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(ht) = p["source_context"]["home_theory"].as_str()
                    && final_map
                        .get(ht)
                        .filter(|t| active(t))
                        .and_then(semantic_kind_of)
                        .is_some_and(|k| k != "theory")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "source_context.home_theory 必须指向 theory",
                    ));
                }
                let mut seen_evs = BTreeSet::new();
                for raw in p["evidence_refs"].as_array().into_iter().flatten() {
                    if let Some(eid) = raw.as_str()
                        && !seen_evs.insert(eid)
                    {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("evidence_refs 重复引用了：{eid}"),
                        ));
                    }
                }
                if let Some(target_branches) = p["target_branches"].as_array()
                    && !target_branches.is_empty()
                {
                    let known = p["target"]
                        .as_str()
                        .and_then(|tid| final_map.get(tid))
                        .filter(|t| active(t))
                        .map(entity_branch_ids);
                    let mut seen = BTreeSet::new();
                    for raw in target_branches {
                        let Some(bid) = raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                        else {
                            out.push(fail(
                                id,
                                "invalid_branch_ref",
                                "target_branches 不能包含空字符串",
                            ));
                            continue;
                        };
                        if !seen.insert(bid) {
                            out.push(fail(
                                id,
                                "invalid_branch_ref",
                                format!("target_branches 重复列出了分支：{bid}"),
                            ));
                        } else if let Some(ref valid_ids) = known
                            && !valid_ids.contains(bid)
                        {
                            out.push(fail(
                                id,
                                "invalid_branch_ref",
                                format!("目标共享对象上不存在 branch_id：{bid}"),
                            ));
                        }
                    }
                }
                if let Some(target_guards) = p["target_guards"].as_array()
                    && !target_guards.is_empty()
                {
                    let known = p["target"]
                        .as_str()
                        .and_then(|tid| final_map.get(tid))
                        .filter(|t| active(t))
                        .map(object_guard_ids);
                    let mut seen = BTreeSet::new();
                    for raw in target_guards {
                        let Some(gid) = raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                        else {
                            out.push(fail(
                                id,
                                "invalid_guard_ref",
                                "target_guards 不能包含空字符串",
                            ));
                            continue;
                        };
                        if !seen.insert(gid) {
                            out.push(fail(
                                id,
                                "invalid_guard_ref",
                                format!("target_guards 重复列出了守卫：{gid}"),
                            ));
                        } else if let Some(ref valid_ids) = known
                            && !valid_ids.contains(gid)
                        {
                            out.push(fail(
                                id,
                                "invalid_guard_ref",
                                format!("目标共享对象上不存在 guard_id：{gid}"),
                            ));
                        }
                    }
                }
            }
            "Debt" => {
                for key in ["obligation", "quantifier"] {
                    if blank(&p[key]) {
                        out.push(missing(key));
                    }
                }
                if matches!(p["status"].as_str(), Some("claimed_paid" | "paid"))
                    && p["paid_by"].as_array().is_none_or(Vec::is_empty)
                {
                    out.push(missing("paid_by（声明已还清时必须引用还清它的对象）"));
                }
            }
            "DialectScope" => {
                let conventions = p["conventions"].as_array();
                if conventions.is_none_or(|c| {
                    c.is_empty()
                        || c.iter()
                            .any(|c| c["evidence_spans"].as_array().is_none_or(Vec::is_empty))
                }) {
                    out.push(missing("conventions（至少一条，且每条都有原文证据）"));
                }
                if blank(&p["label"]) {
                    out.push(missing("label"));
                }
                let mut scope_seen = BTreeSet::from([id]);
                let mut cur_parent = p["parent_scope"].as_str();
                while let Some(pid) = cur_parent {
                    if !scope_seen.insert(pid) {
                        out.push(fail(
                            id,
                            "scope_cycle",
                            "约定卡的 parent_scope 继承链不能形成环",
                        ));
                        break;
                    }
                    cur_parent = final_map
                        .get(pid)
                        .filter(|o| active(o) && o.kind == "DialectScope")
                        .and_then(|o| o.payload["payload"]["parent_scope"].as_str());
                }
                let mut seen_symbols: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();
                let mut seen_symbol_ids = BTreeSet::new();
                for sym in p["local_symbols"].as_array().into_iter().flatten() {
                    let Some(name) = sym["symbol"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        out.push(missing("local_symbols[].symbol"));
                        continue;
                    };
                    let explicit_sid = sym["symbol_id"].as_str().map(str::trim);
                    if let Some(sid) = explicit_sid {
                        if !is_valid_fragment_key(sid) {
                            out.push(fail(
                                id,
                                "invalid_arg",
                                format!("local_symbols[].symbol_id 非法：{sid}"),
                            ));
                        } else if !seen_symbol_ids.insert(sid.to_owned()) {
                            out.push(fail(
                                id,
                                "duplicate_local_symbol_id",
                                format!("同一约定卡内存在重复的 symbol_id：{sid}"),
                            ));
                        }
                    }
                    let is_overloaded = sym["role"].as_str() == Some("overloaded");
                    let sid_opt = explicit_sid.filter(|s| !s.is_empty()).map(str::to_owned);
                    if let Some((prev_overloaded, prev_sid)) = seen_symbols.get(name) {
                        let allowed_overload = (*prev_overloaded || is_overloaded)
                            && sid_opt.is_some()
                            && prev_sid.is_some()
                            && &sid_opt != prev_sid;
                        if !allowed_overload {
                            out.push(fail(
                                id,
                                "duplicate_local_symbol",
                                format!("同一约定卡内重复声明了局部符号：{name}"),
                            ));
                        }
                    } else {
                        seen_symbols.insert(name.to_owned(), (is_overloaded, sid_opt));
                    }
                    if blank(&sym["meaning"]) {
                        out.push(missing("local_symbols[].meaning"));
                    }
                }
            }
            "RepresentationCore" => {
                if p["preferred_labels"]
                    .as_array()
                    .is_none_or(|v| v.is_empty() || v.iter().any(|l| blank(&l["label"])))
                {
                    out.push(missing("preferred_labels"));
                }
                if blank(&p["home_theory"]) {
                    out.push(missing("home_theory"));
                }
                if blank(&p["carrier"]["text"]) {
                    out.push(missing("carrier.text"));
                }
                if p["aliases"]
                    .as_array()
                    .is_some_and(|aliases| aliases.iter().any(blank))
                {
                    out.push(fail(id, "invalid_arg", "aliases 不能包含空字符串"));
                }
                for op in p["operations"].as_array().into_iter().flatten() {
                    if blank(&op["name"]) || blank(&op["signature"]["text"]) {
                        out.push(missing("operations[].name 与 operations[].signature.text"));
                    }
                }
                if let Some(rep_obj) = p["represented_object"].as_str()
                    && final_map
                        .get(rep_obj)
                        .filter(|t| active(t))
                        .and_then(semantic_kind_of)
                        == Some("theory")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "represented_object 应指向概念、数学对象、精确说法或题型，不能指向 theory",
                    ));
                }
                if let Some(dp) = p["default_profile"].as_str()
                    && let Some(prof) = final_map
                        .get(dp)
                        .filter(|o| active(o) && o.kind == "OperationalProfile")
                    && prof.payload["payload"]["representation_core"].as_str() != Some(id)
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "default_profile 必须属于当前表示核（representation_core 一致）",
                    ));
                }
            }
            "RepresentationBinding" => {
                if blank(&p["dialect_scope"]) {
                    out.push(missing("dialect_scope"));
                }
                if blank(&p["representation"]) {
                    out.push(missing("representation"));
                }
                let scope_syms = p["dialect_scope"]
                    .as_str()
                    .and_then(|ds| final_map.get(ds))
                    .filter(|o| active(o) && o.kind == "DialectScope")
                    .map(scope_symbol_ids);
                let symbols = p["symbol_map"].as_array();
                if symbols.is_none_or(|items| {
                    items.is_empty()
                        || items
                            .iter()
                            .any(|e| blank(&e["local_symbol"]) || blank(&e["target_expr"]["text"]))
                }) {
                    out.push(missing(
                        "symbol_map（至少一条，且每条都有 local_symbol 与 target_expr.text）",
                    ));
                } else {
                    let mut seen_sids = BTreeSet::new();
                    for entry in symbols.into_iter().flatten() {
                        if let Some(raw_sid) = entry.get("symbol_id").and_then(Value::as_str) {
                            let sid = raw_sid.trim();
                            if sid.is_empty() {
                                out.push(fail(
                                    id,
                                    "invalid_arg",
                                    "symbol_map[].symbol_id 不能为空字符串",
                                ));
                            } else if !seen_sids.insert(sid.to_owned()) {
                                out.push(fail(
                                    id,
                                    "duplicate_local_symbol_id",
                                    format!("symbol_map 重复映射了 symbol_id：{sid}"),
                                ));
                            } else if let Some(ref known) = scope_syms
                                && !known.contains(sid)
                            {
                                out.push(fail(
                                    id,
                                    "referenced_local_symbol",
                                    format!(
                                        "symbol_map 引用的局部符号 symbol_id={sid} 不在所属约定卡的 local_symbols 中或已被删除"
                                    ),
                                ));
                            }
                        }
                    }
                }
                if let Some(op_id) = p["operational_profile"].as_str()
                    && let Some(rep_id) = p["representation"].as_str()
                    && let Some(prof) = final_map
                        .get(op_id)
                        .filter(|o| active(o) && o.kind == "OperationalProfile")
                    && prof.payload["payload"]["representation_core"].as_str() != Some(rep_id)
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "operational_profile 必须属于当前表示绑定指向的表示核（representation 一致）",
                    ));
                }
                let has_spans = p["evidence_spans"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
                let has_evs = p["evidence_refs"].as_array().is_some_and(|v| !v.is_empty());
                if !has_spans && !has_evs {
                    out.push(missing(
                        "evidence_spans 或 evidence_refs（每条表示绑定至少 1 条原文证据或结构化证据）",
                    ));
                }
                let mut seen_evs = BTreeSet::new();
                for raw in p["evidence_refs"].as_array().into_iter().flatten() {
                    if let Some(eid) = raw.as_str()
                        && !seen_evs.insert(eid)
                    {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("evidence_refs 重复引用了：{eid}"),
                        ));
                    }
                }
            }
            "ProofContext" => {
                if blank(&p["dialect_scope"]) {
                    out.push(missing("dialect_scope"));
                }
                let mut seen_locals = BTreeSet::new();
                for local in p["introduced_locals"].as_array().into_iter().flatten() {
                    let Some(name) = local["name"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        out.push(missing("introduced_locals[].name"));
                        continue;
                    };
                    if !seen_locals.insert(name.to_owned()) {
                        out.push(fail(
                            id,
                            "duplicate_local_symbol",
                            format!("同一证明上下文内重复声明了局部量：{name}"),
                        ));
                    }
                    if blank(&local["type"]) {
                        out.push(missing("introduced_locals[].type"));
                    }
                }
                let contexts = proof_context_map(final_map);
                let (ancestors, cyclic) = context_chain(&contexts, id);
                if cyclic {
                    out.push(fail(
                        id,
                        "context_cycle",
                        "ProofContext 的 parent_context 链形成环，必须保持无环树结构",
                    ));
                }
                let ancestor_set: BTreeSet<&str> = ancestors.into_iter().collect();
                let mut seen_assumptions = BTreeSet::new();
                for asm in p["introduced_assumptions"].as_array().into_iter().flatten() {
                    let Some(aid) = asm["assumption_id"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        out.push(missing("introduced_assumptions[].assumption_id"));
                        continue;
                    };
                    if !seen_assumptions.insert(aid.to_owned()) {
                        out.push(fail(
                            id,
                            "duplicate_assumption_id",
                            format!("同一证明上下文内重复声明了 assumption_id：{aid}"),
                        ));
                    }
                    if blank(&asm["surface_statement"]["text"]) {
                        out.push(missing("introduced_assumptions[].surface_statement.text"));
                    }
                    if !cyclic
                        && let Some(expr_id) = asm["expression"].as_str()
                        && let Some(expr_obj) = final_map
                            .get(expr_id)
                            .filter(|t| active(t) && t.kind == "ExpressionCandidate")
                        && let Some(expr_ctx) =
                            expr_obj.payload["payload"]["proof_context"].as_str()
                        && !ancestor_set.contains(expr_ctx)
                    {
                        out.push(fail(
                            id,
                            "expression_out_of_scope",
                            format!(
                                "假设 {aid} 引用的表达式 {expr_id} 属于非祖先上下文 {expr_ctx}，禁止跨兄弟分支引用"
                            ),
                        ));
                    }
                }
                let discharged = p["discharged_assumptions"].as_array();
                if let Some(items) = discharged {
                    let parent_id = p["parent_context"].as_str();
                    let parent_active = parent_id.is_some_and(|pid| {
                        final_map
                            .get(pid)
                            .is_some_and(|t| active(t) && t.kind == "ProofContext")
                    });
                    let parent_effective: BTreeSet<(String, String)> = if !cyclic && parent_active {
                        materialize_effective_assumptions_from_map(
                            &contexts,
                            parent_id.expect("checked"),
                        )
                        .into_iter()
                        .filter_map(|v| {
                            Some((
                                v["proof_context"].as_str()?.to_owned(),
                                v["assumption_id"].as_str()?.to_owned(),
                            ))
                        })
                        .collect()
                    } else {
                        BTreeSet::new()
                    };
                    let mut seen_discharged = BTreeSet::new();
                    for item in items {
                        let Some(pc) = item["proof_context"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            out.push(missing("discharged_assumptions[].proof_context"));
                            continue;
                        };
                        let Some(aid) = item["assumption_id"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            out.push(missing("discharged_assumptions[].assumption_id"));
                            continue;
                        };
                        if !seen_discharged.insert((pc.to_owned(), aid.to_owned())) {
                            out.push(fail(
                                id,
                                "duplicate_assumption_id",
                                format!("discharged_assumptions 重复释放了 {pc}#asm/{aid}"),
                            ));
                            continue;
                        }
                        if !cyclic
                            && (parent_id.is_none()
                                || (parent_active
                                    && !parent_effective
                                        .contains(&(pc.to_owned(), aid.to_owned()))))
                        {
                            out.push(fail(
                                id,
                                "assumption_out_of_scope",
                                format!("不能释放不在父上下文有效假设链上的假设：{pc}#asm/{aid}"),
                            ));
                        }
                    }
                }
            }
            "ProofState" => {
                if blank(&p["context"]) {
                    out.push(missing("context"));
                }
                let goals = p["goals"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                match p["state_kind"].as_str() {
                    Some("open") if goals.is_empty() => {
                        out.push(fail(
                            id,
                            "empty_open_goals",
                            "待证状态（state_kind = open）至少需要一个目标（goals）",
                        ));
                    }
                    Some("closed") if !goals.is_empty() => {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            "已闭环状态（state_kind = closed）不能保留未证目标（goals）",
                        ));
                    }
                    _ => {}
                }
                if let Some(ctx_id) = p["context"].as_str()
                    && final_map
                        .get(ctx_id)
                        .is_some_and(|t| active(t) && t.kind == "ProofContext")
                {
                    let contexts = proof_context_map(final_map);
                    let (ancestors, cyclic) = context_chain(&contexts, ctx_id);
                    if !cyclic {
                        let ancestor_set: BTreeSet<&str> = ancestors.into_iter().collect();
                        for goal in goals.iter().filter_map(Value::as_str) {
                            if let Some(expr_obj) = final_map
                                .get(goal)
                                .filter(|t| active(t) && t.kind == "ExpressionCandidate")
                                && let Some(expr_ctx) =
                                    expr_obj.payload["payload"]["proof_context"].as_str()
                                && !ancestor_set.contains(expr_ctx)
                            {
                                out.push(fail(
                                    id,
                                    "expression_out_of_scope",
                                    format!(
                                        "目标表达式 {goal} 属于非祖先上下文 {expr_ctx}，与状态上下文 {ctx_id} 不兼容"
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            "ProofTransition" => {
                let inputs = p["input_states"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let outputs = p["output_states"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                if inputs.is_empty() {
                    out.push(fail(
                        id,
                        "empty_input_states",
                        "证明过渡（proof_transition）至少需要一个 input_states",
                    ));
                }
                if p["transition_kind"].as_str() != Some("close") && outputs.is_empty() {
                    out.push(fail(
                        id,
                        "empty_output_states",
                        "非 close 类型的证明过渡至少需要一个 output_states",
                    ));
                }
                if blank(&p["operator_label"]) {
                    out.push(missing("operator_label"));
                }
                for inst in p["instantiations"].as_array().into_iter().flatten() {
                    if blank(&inst["binder"]) || blank(&inst["value_expr"]) {
                        out.push(missing(
                            "instantiations[].binder 与 instantiations[].value_expr",
                        ));
                    }
                }
                let used = p["used_assumptions"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let discharged = p["discharges_assumptions"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                if !used.is_empty() || !discharged.is_empty() {
                    let contexts = proof_context_map(final_map);
                    let input_effective: Vec<(&str, &str, BTreeSet<(String, String)>)> = inputs
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(|sid| {
                            let st = final_map
                                .get(sid)
                                .filter(|t| active(t) && t.kind == "ProofState")?;
                            let cid = st.payload["payload"]["context"].as_str()?;
                            let ctx = final_map
                                .get(cid)
                                .filter(|t| active(t) && t.kind == "ProofContext")?;
                            let (_, cyclic) = context_chain(&contexts, cid);
                            if cyclic {
                                return None;
                            }
                            let eff = materialize_effective_assumptions_from_map(
                                &contexts,
                                ctx.object_id.as_str(),
                            )
                            .into_iter()
                            .filter_map(|v| {
                                Some((
                                    v["proof_context"].as_str()?.to_owned(),
                                    v["assumption_id"].as_str()?.to_owned(),
                                ))
                            })
                            .collect();
                            Some((sid, cid, eff))
                        })
                        .collect();
                    for (field, list) in [
                        ("used_assumptions", used),
                        ("discharges_assumptions", discharged),
                    ] {
                        for item in list {
                            let Some(pc) = item["proof_context"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            else {
                                out.push(missing(&format!("{field}[].proof_context")));
                                continue;
                            };
                            let Some(aid) = item["assumption_id"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            else {
                                out.push(missing(&format!("{field}[].assumption_id")));
                                continue;
                            };
                            let key = (pc.to_owned(), aid.to_owned());
                            if let Some((bad_state, bad_ctx, _)) = input_effective
                                .iter()
                                .find(|(_, _, eff)| !eff.contains(&key))
                            {
                                out.push(fail(
                                    id,
                                    "assumption_out_of_scope",
                                    format!(
                                        "{field} 引用的假设 {pc}#asm/{aid} 不在输入状态 {bad_state}（上下文 {bad_ctx}）的有效假设链内或已被释放"
                                    ),
                                ));
                            }
                        }
                    }
                }
                if let Some(tr_ref) = p["transport_ref"].as_object() {
                    let tid = tr_ref
                        .get("transport")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if tid.trim().is_empty() {
                        out.push(missing("transport_ref.transport"));
                    } else if let Some(t_obj) = final_map
                        .get(tid)
                        .filter(|o| active(o) && o.kind == "Transport")
                    {
                        let tp = &t_obj.payload["payload"];
                        let t_src = tp["source_representation"].as_str().unwrap_or("");
                        let t_dst = tp["target_representation"].as_str().unwrap_or("");
                        let rev_tid = tr_ref
                            .get("reverse_transport")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let mut has_valid_rev_transport = false;
                        if let Some(rtid) = rev_tid
                            && let Some(rt_obj) = final_map
                                .get(rtid)
                                .filter(|o| active(o) && o.kind == "Transport")
                        {
                            let rtp = &rt_obj.payload["payload"];
                            if rtp["source_representation"].as_str() == Some(t_dst)
                                && rtp["target_representation"].as_str() == Some(t_src)
                            {
                                has_valid_rev_transport = true;
                            } else {
                                out.push(fail(
                                    id,
                                    "unidirectional_transport_reversal",
                                    format!(
                                        "transport_ref.reverse_transport ({rtid}) 的端点必须与原 transport ({tid}) 严格相反"
                                    ),
                                ));
                            }
                        }
                        if tr_ref.get("direction").and_then(Value::as_str) == Some("reverse")
                            && tp["transport_tier"].as_str() != Some("equivalence")
                        {
                            let has_backed_reverse_map = !tp["reverse_map"].is_null()
                                && !blank(&tp["reverse_map"]["text"])
                                && tp["reverse_evidence_refs"]
                                    .as_array()
                                    .is_some_and(|items| !items.is_empty());
                            if !has_backed_reverse_map && !has_valid_rev_transport {
                                out.push(fail(
                                    id,
                                    "unidirectional_transport_reversal",
                                    format!(
                                        "不能直接反向使用非 equivalence 运输 {tid}：需要带 reverse_evidence_refs 的 reverse_map，或显式提供反向 reverse_transport"
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            "ExpressionCandidate" => {
                if blank(&p["surface_latex"]) {
                    out.push(missing("surface_latex"));
                }
                if blank(&p["dialect_scope"]) {
                    out.push(missing("dialect_scope"));
                }
                if p["symbol_refs"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(blank))
                {
                    out.push(fail(id, "invalid_arg", "symbol_refs 不能包含空字符串"));
                } else {
                    for sref in p["symbol_refs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        if let Some((ds_id, sid)) = sref.split_once("#sym/")
                            && ds_id.starts_with("mathscape:dialect-scope/")
                        {
                            match final_map
                                .get(ds_id)
                                .filter(|o| active(o) && o.kind == "DialectScope")
                            {
                                None => out.push(fail(
                                    id,
                                    "inactive_or_invalid_reference",
                                    format!("symbol_refs 指向不存在或已退役的约定卡：{ds_id}"),
                                )),
                                Some(scope) if !scope_symbol_ids(scope).contains(sid) => {
                                    out.push(fail(
                                        id,
                                        "referenced_local_symbol",
                                        format!(
                                            "symbol_refs 引用的局部符号 {ds_id}#sym/{sid} 不存在或已被删除"
                                        ),
                                    ));
                                }
                                Some(_) => {}
                            }
                        }
                    }
                }
                if let Some(art) = p["parsed_ast_artifact"].as_str()
                    && StableId::parse(art).is_err()
                {
                    out.push(fail(
                        id,
                        "invalid_arg",
                        format!("parsed_ast_artifact 不是有效的稳定 ID：{art}"),
                    ));
                }
                let mut seen_spans = BTreeSet::new();
                for raw in p["source_spans"].as_array().into_iter().flatten() {
                    if let Some(sid) = raw.as_str()
                        && !seen_spans.insert(sid)
                    {
                        out.push(fail(
                            id,
                            "invalid_evidence",
                            format!("source_spans 重复引用了：{sid}"),
                        ));
                    }
                }
            }
            "Evidence" => {
                let kind = p["evidence_kind"].as_str().unwrap_or_default();
                if matches!(kind, "parser_output" | "human_review") {
                    out.push(fail(
                        id,
                        "forbidden_evidence_kind",
                        "parser_output 与 human_review 仅由系统或用户签发",
                    ));
                }
                let spans = p["source_spans"].as_array().cloned().unwrap_or_default();
                let mut seen_spans = BTreeSet::new();
                for raw in &spans {
                    if let Some(sid) = raw.as_str()
                        && !seen_spans.insert(sid.to_owned())
                    {
                        out.push(fail(
                            id,
                            "invalid_evidence",
                            format!("source_spans 重复引用了：{sid}"),
                        ));
                    }
                }
                let receipts = p["receipt_refs"].as_array().cloned().unwrap_or_default();
                let mut seen_receipts = BTreeSet::new();
                let mut has_sage = false;
                let mut has_lean = false;
                for rec in &receipts {
                    let rkind = rec["kind"].as_str().unwrap_or_default();
                    let rid = rec["id"].as_str().unwrap_or_default().trim();
                    if rid.is_empty() || !is_valid_receipt_id(rkind, rid) {
                        out.push(fail(
                            id,
                            "invalid_receipt_ref",
                            format!("receipt_refs 格式非法（kind={rkind}，id={rid}）"),
                        ));
                        continue;
                    }
                    if !seen_receipts.insert((rkind.to_owned(), rid.to_owned())) {
                        out.push(fail(
                            id,
                            "invalid_receipt_ref",
                            format!("receipt_refs 重复引用了：{rid}"),
                        ));
                    }
                    if rkind == "sage_receipt" {
                        has_sage = true;
                    } else if rkind == "lean_receipt" {
                        has_lean = true;
                    }
                    if kind == "computation" && rkind != "sage_receipt" {
                        out.push(fail(
                            id,
                            "invalid_receipt_ref",
                            "computation 证据只能绑定 sage_receipt，不能用 scene / sketch 冒充计算结论",
                        ));
                    } else if matches!(kind, "typecheck" | "kernel_certificate")
                        && rkind != "lean_receipt"
                    {
                        out.push(fail(
                            id,
                            "invalid_receipt_ref",
                            format!("{kind} 证据只能绑定 lean_receipt"),
                        ));
                    }
                }
                match kind {
                    "source_quote" if spans.is_empty() => {
                        out.push(missing(
                            "source_spans（source_quote 至少需要 1 条原文片段）",
                        ));
                    }
                    "computation" if !has_sage => {
                        out.push(fail(
                            id,
                            "missing_verified_receipt",
                            "computation 证据必须引用至少 1 条本地 sage_receipt",
                        ));
                    }
                    "typecheck" | "kernel_certificate" if !has_lean => {
                        out.push(fail(
                            id,
                            "missing_verified_receipt",
                            format!("{kind} 证据必须引用至少 1 条本地 lean_receipt"),
                        ));
                    }
                    "counterexample" => {
                        if blank(&p["refutation_scope"]) {
                            out.push(missing("refutation_scope"));
                        }
                        match p["witness_summary"].as_object() {
                            None => out.push(missing("witness_summary")),
                            Some(ws) => {
                                let has_assign = ws
                                    .get("assignment")
                                    .and_then(Value::as_object)
                                    .is_some_and(|m| !m.is_empty());
                                if !has_assign
                                    || blank(&ws["expected_if_valid"])
                                    || blank(&ws["actual"])
                                {
                                    out.push(missing(
                                        "witness_summary（需包含非空 assignment、expected_if_valid 与 actual）",
                                    ));
                                }
                            }
                        }
                    }
                    "llm_analysis" if blank(&p["summary"]) => {
                        out.push(missing("summary（llm_analysis 需填写分析摘要）"));
                    }
                    _ => {}
                }
                let broken_guards = p["broken_guards"].as_array().cloned().unwrap_or_default();
                if !broken_guards.is_empty() {
                    if kind != "counterexample" {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            "broken_guards 仅允许出现在 evidence_kind = counterexample 上",
                        ));
                    } else {
                        let mut available_guards = BTreeSet::new();
                        let mut all_supports_resolved = true;
                        let supports = p["supports"].as_array().cloned().unwrap_or_default();
                        if supports.is_empty() {
                            out.push(fail(
                                id,
                                "invalid_guard_ref",
                                "指定 broken_guards 时，supports 不能为空",
                            ));
                        } else {
                            for raw in &supports {
                                let Some(tid) = raw.as_str() else {
                                    continue;
                                };
                                match final_map.get(tid).filter(|o| active(o)) {
                                    Some(obj) => available_guards.extend(object_guard_ids(obj)),
                                    None => all_supports_resolved = false,
                                }
                            }
                            let mut seen_g = BTreeSet::new();
                            for raw in &broken_guards {
                                let Some(gid) =
                                    raw.as_str().map(str::trim).filter(|s| !s.is_empty())
                                else {
                                    out.push(fail(
                                        id,
                                        "invalid_guard_ref",
                                        "broken_guards 不能包含空字符串",
                                    ));
                                    continue;
                                };
                                if !seen_g.insert(gid.to_owned()) {
                                    out.push(fail(
                                        id,
                                        "invalid_guard_ref",
                                        format!("broken_guards 重复列出了守卫：{gid}"),
                                    ));
                                } else if all_supports_resolved && !available_guards.contains(gid) {
                                    out.push(fail(
                                        id,
                                        "invalid_guard_ref",
                                        format!("supports 指向的活动对象中不存在 guard_id：{gid}"),
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            "OperationalProfile" => {
                if blank(&p["representation_core"]) {
                    out.push(missing("representation_core"));
                }
                if blank(&p["label"]) {
                    out.push(missing("label"));
                }
                if p["preferred_operators"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(blank))
                {
                    out.push(fail(
                        id,
                        "invalid_arg",
                        "preferred_operators 不能包含空字符串",
                    ));
                }
            }
            "TheoryAdapter" => {
                if blank(&p["label"]) {
                    out.push(missing("label"));
                }
                if blank(&p["source"]) {
                    out.push(missing("source"));
                }
                if blank(&p["target_theory"]) {
                    out.push(missing("target_theory"));
                }
                let src_obj = p["source"]
                    .as_str()
                    .and_then(|s| final_map.get(s))
                    .filter(|o| active(o));
                if let Some(src) = src_obj
                    && src.kind == "SemanticEntity"
                    && semantic_kind_of(src) != Some("theory")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "theory_adapter.source 为 SemanticEntity 时必须指向 theory",
                    ));
                }
                if let Some(dst) = p["target_theory"]
                    .as_str()
                    .and_then(|s| final_map.get(s))
                    .filter(|o| active(o))
                    && semantic_kind_of(dst) != Some("theory")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "theory_adapter.target_theory 必须指向 theory",
                    ));
                }
                let sym_map = p["symbol_map"].as_array().cloned().unwrap_or_default();
                let asm_map = p["assumption_map"].as_array().cloned().unwrap_or_default();
                if sym_map.is_empty() && asm_map.is_empty() {
                    out.push(missing(
                        "symbol_map 或 assumption_map（至少提供一项，禁止空壳适配器）",
                    ));
                }
                let src_scope_syms = src_obj
                    .filter(|o| o.kind == "DialectScope")
                    .map(scope_symbol_ids);
                for entry in &sym_map {
                    if blank(&entry["source_symbol"]) || blank(&entry["target_expr"]["text"]) {
                        out.push(missing(
                            "symbol_map[].source_symbol 与 symbol_map[].target_expr.text",
                        ));
                    }
                    if let Some(raw_sid) = entry.get("source_symbol_id").and_then(Value::as_str) {
                        let sid = raw_sid.trim();
                        if sid.is_empty() {
                            out.push(fail(
                                id,
                                "invalid_arg",
                                "symbol_map[].source_symbol_id 不能为空字符串",
                            ));
                        } else if let Some(ref known) = src_scope_syms
                            && !known.contains(sid)
                        {
                            out.push(fail(
                                id,
                                "referenced_local_symbol",
                                format!(
                                    "theory_adapter 引用的局部符号 source_symbol_id={sid} 不在源约定卡中"
                                ),
                            ));
                        }
                    }
                }
                for entry in &asm_map {
                    if blank(&entry["source_assumption"]) || blank(&entry["target_assumption"]) {
                        out.push(missing(
                            "assumption_map[].source_assumption 与 assumption_map[].target_assumption",
                        ));
                    }
                }
                let req_guards =
                    validate_guards(id, &p["required_guards"], "required_guards", &mut out);
                let inv_guards =
                    validate_guards(id, &p["inverse_guards"], "inverse_guards", &mut out);
                for dup in req_guards.intersection(&inv_guards) {
                    out.push(fail(
                        id,
                        "duplicate_guard_id",
                        format!("required_guards 与 inverse_guards 存在重复的 guard_id：{dup}"),
                    ));
                }
                if p["preserved_properties"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(blank))
                {
                    out.push(fail(
                        id,
                        "invalid_arg",
                        "preserved_properties 不能包含空字符串",
                    ));
                }
                for ex in p["exceptions"].as_array().into_iter().flatten() {
                    if blank(&ex["case"]["text"]) || blank(&ex["reason"]) {
                        out.push(missing("exceptions[].case.text 与 exceptions[].reason"));
                    }
                }
                let has_lost = p["lost_information"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty());
                if p["directionality"].as_str() == Some("bidirectional")
                    && has_lost
                    && inv_guards.is_empty()
                {
                    out.push(fail(
                        id,
                        "contradictory_bidirectionality",
                        "lost_information 非空且未提供 inverse_guards 时，不能声明 directionality = bidirectional",
                    ));
                }
            }
            "Inference" => {
                if blank(&p["operator_label"]) {
                    out.push(missing("operator_label"));
                }
                let rep = p["representation"].as_str().unwrap_or("");
                let concl = p["conclusion"].as_str().unwrap_or("");
                let mut seen_premises = BTreeSet::new();
                for raw in p["premises"].as_array().into_iter().flatten() {
                    if let Some(pid) = raw.as_str() {
                        if pid == concl && !concl.is_empty() {
                            out.push(fail(
                                id,
                                "self_cyclic_inference",
                                format!(
                                    "inference 的 conclusion ({concl}) 不能同时出现在 premises 中"
                                ),
                            ));
                        }
                        if !seen_premises.insert(pid) {
                            out.push(fail(
                                id,
                                "invalid_arg",
                                format!("inference.premises 重复引用了：{pid}"),
                            ));
                        }
                        if let Some(st_rep) = state_representation(final_map, pid)
                            && !rep.is_empty()
                            && st_rep != rep
                        {
                            out.push(fail(
                                id,
                                "cross_representation_inference",
                                format!(
                                    "前提状态 {pid} 属于表示核 {st_rep}，与 inference.representation ({rep}) 不一致；跨表示请改用 transport"
                                ),
                            ));
                        }
                    }
                }
                if !concl.is_empty()
                    && let Some(st_rep) = state_representation(final_map, concl)
                    && !rep.is_empty()
                    && st_rep != rep
                {
                    out.push(fail(
                        id,
                        "cross_representation_inference",
                        format!(
                            "结论状态 {concl} 属于表示核 {st_rep}，与 inference.representation ({rep}) 不一致；跨表示请改用 transport"
                        ),
                    ));
                }
                if p["level"].as_str() == Some("macro_level") && blank(&p["macro_ref"]) {
                    out.push(missing("macro_ref（level = macro_level 时必填）"));
                }
                let mut seen_exp = BTreeSet::new();
                for raw in p["expands_to"].as_array().into_iter().flatten() {
                    if let Some(eid) = raw.as_str()
                        && !seen_exp.insert(eid)
                    {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("inference.expands_to 重复引用了：{eid}"),
                        ));
                    }
                }
                if inference_expansion_in_cycle(final_map, id) {
                    out.push(fail(
                        id,
                        "inference_expansion_cycle",
                        "inference.expands_to 展开链存在环路",
                    ));
                }
                let mut seen_evs = BTreeSet::new();
                for raw in p["evidence_refs"].as_array().into_iter().flatten() {
                    if let Some(eid) = raw.as_str()
                        && !seen_evs.insert(eid)
                    {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("inference.evidence_refs 重复引用了：{eid}"),
                        ));
                    }
                }
            }
            "Transport" => {
                if blank(&p["label"]) {
                    out.push(missing("label"));
                }
                if blank(&p["forward_map"]["text"]) {
                    out.push(missing("forward_map.text"));
                }
                let src = p["source_representation"].as_str().unwrap_or("");
                let dst = p["target_representation"].as_str().unwrap_or("");
                if !src.is_empty() && src == dst {
                    out.push(fail(
                        id,
                        "same_representation_transport",
                        "transport.source_representation 与 target_representation 不能相同；同表示内请使用 inference",
                    ));
                }
                let rev_missing = p["reverse_map"].is_null() || blank(&p["reverse_map"]["text"]);
                if p["transport_tier"].as_str() == Some("equivalence") && rev_missing {
                    out.push(fail(
                        id,
                        "missing_reverse_map",
                        "transport_tier = equivalence 必须同时提供非空的 forward_map 与 reverse_map",
                    ));
                } else if !p["reverse_map"].is_null() && blank(&p["reverse_map"]["text"]) {
                    out.push(missing("reverse_map.text"));
                }
                validate_guards(id, &p["preconditions"], "preconditions", &mut out);
                if p["preserved_invariants"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(blank))
                {
                    out.push(fail(
                        id,
                        "invalid_arg",
                        "preserved_invariants 不能包含空字符串",
                    ));
                }
                for ex in p["exclusions"].as_array().into_iter().flatten() {
                    if blank(&ex["case"]["text"]) || blank(&ex["reason"]) {
                        out.push(missing("exclusions[].case.text 与 exclusions[].reason"));
                    }
                    let mut seen_ex_ev = BTreeSet::new();
                    for raw in ex["evidence_refs"].as_array().into_iter().flatten() {
                        if let Some(eid) = raw.as_str()
                            && !seen_ex_ev.insert(eid)
                        {
                            out.push(fail(
                                id,
                                "invalid_arg",
                                format!("exclusions[].evidence_refs 重复引用了：{eid}"),
                            ));
                        }
                    }
                }
                for field in [
                    "rebuild_evidence_refs",
                    "reverse_evidence_refs",
                    "witness_transitions",
                ] {
                    let mut seen = BTreeSet::new();
                    for raw in p[field].as_array().into_iter().flatten() {
                        if let Some(rid) = raw.as_str()
                            && !seen.insert(rid)
                        {
                            out.push(fail(
                                id,
                                "invalid_arg",
                                format!("transport.{field} 重复引用了：{rid}"),
                            ));
                        }
                    }
                }
            }
            "Macro" => {
                if blank(&p["label"]) {
                    out.push(missing("label"));
                }
                if blank(&p["contract"]["text"]) {
                    out.push(missing("contract.text"));
                }
                if let Some(did) = p["declaration"].as_str()
                    && final_map
                        .get(did)
                        .filter(|o| active(o))
                        .and_then(semantic_kind_of)
                        .is_some_and(|k| k != "declaration")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "macro.declaration 必须指向 declaration",
                    ));
                }
                if let Some(mid) = p["method_pattern"].as_str()
                    && final_map
                        .get(mid)
                        .filter(|o| active(o))
                        .and_then(semantic_kind_of)
                        .is_some_and(|k| k != "method_pattern")
                {
                    out.push(fail(
                        id,
                        "invalid_reference_kind",
                        "macro.method_pattern 必须指向 method_pattern",
                    ));
                }
                let exp_refs = p["expansion_refs"].as_array().cloned().unwrap_or_default();
                let mut seen_exp = BTreeSet::new();
                for entry in &exp_refs {
                    let ek = entry["kind"].as_str().unwrap_or("");
                    let eid = entry["id"].as_str().map(str::trim).unwrap_or("");
                    if eid.is_empty() {
                        out.push(missing("expansion_refs[].id"));
                    } else if !seen_exp.insert((ek.to_owned(), eid.to_owned())) {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("macro.expansion_refs 重复引用了：{ek}:{eid}"),
                        ));
                    }
                }
                let has_trust_boundary = !blank(&p["trust_boundary_note"])
                    && p["evidence_refs"]
                        .as_array()
                        .is_some_and(|items| !items.is_empty());
                if exp_refs.is_empty() && !has_trust_boundary {
                    out.push(fail(
                        id,
                        "unexpandable_macro",
                        "macro.expansion_refs 为空时，必须同时提供 trust_boundary_note 与非空 evidence_refs",
                    ));
                }
                if macro_in_cycle(final_map, id) {
                    out.push(fail(
                        id,
                        "macro_cycle",
                        "macro 展开链（Macro -> Inference -> macro_ref）存在环路",
                    ));
                }
                if p["trigger_cues"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| blank(&item["text"])))
                {
                    out.push(missing("macro.trigger_cues[].text"));
                }
                let mut seen_evs = BTreeSet::new();
                for raw in p["evidence_refs"].as_array().into_iter().flatten() {
                    if let Some(eid) = raw.as_str()
                        && !seen_evs.insert(eid)
                    {
                        out.push(fail(
                            id,
                            "invalid_arg",
                            format!("macro.evidence_refs 重复引用了：{eid}"),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Debts attached to an object retired by this request become obsolete
/// (system transition, S6.5). Returns the ids it changed.
pub fn obsolete_orphaned_debts(final_map: &mut BTreeMap<String, MapEditObject>) -> Vec<String> {
    let inactive: BTreeSet<String> = final_map
        .values()
        .filter(|o| !active(o))
        .map(|o| o.object_id.clone())
        .collect();
    let mut changed = vec![];
    for o in final_map.values_mut() {
        if o.kind == "Debt"
            && active(o)
            && o.payload["payload"]["attached_to"]
                .as_str()
                .is_some_and(|t| inactive.contains(t))
        {
            o.payload["payload"]["status"] = json!("obsolete");
            o.lifecycle = "deprecated".into();
            changed.push(o.object_id.clone());
        }
    }
    changed
}

/// Distinct independence keys for `method_pattern.instance_refs`.
///
/// Two proofs targeting the exact same declaration (or two source proof units
/// proving/solving the exact same statement/problem unit) collapse to one key
/// so a single theorem cannot be double-counted to trigger promotion.
pub fn distinct_method_instance_keys(
    final_map: &BTreeMap<String, MapEditObject>,
    instance_refs: &[String],
) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for raw in instance_refs {
        let Some(target) = final_map.get(raw).filter(|t| active(t)) else {
            continue;
        };
        let key = match target.kind.as_str() {
            "SemanticEntity" => target.payload["payload"]["proof"]["target_declaration"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(|decl| format!("decl:{decl}"))
                .unwrap_or_else(|| format!("obj:{raw}")),
            "SourceSemanticUnit" => {
                let rel_target = final_map.values().find_map(|o| {
                    if o.kind != "SourceUnitRelation" || !active(o) {
                        return None;
                    }
                    let rel = o.payload["payload"]["relation"].as_str()?;
                    if !matches!(rel, "proves" | "solves") {
                        return None;
                    }
                    let src = o
                        .endpoints
                        .iter()
                        .find(|e| e.role().as_str() == "source")?
                        .entity()
                        .as_str();
                    if src != raw {
                        return None;
                    }
                    let dst = o
                        .endpoints
                        .iter()
                        .find(|e| e.role().as_str() == "target")?
                        .entity()
                        .as_str();
                    Some(format!("unit_target:{dst}"))
                });
                rel_target
                    .or_else(|| {
                        final_map.values().find_map(|o| {
                            if o.kind != "Alignment" || !active(o) {
                                return None;
                            }
                            if o.payload["payload"]["source"].as_str() != Some(raw.as_str()) {
                                return None;
                            }
                            let aligned_id = o.payload["payload"]["target"].as_str()?;
                            let aligned = final_map.get(aligned_id).filter(|t| active(t))?;
                            if semantic_kind_of(aligned) != Some("proof") {
                                return None;
                            }
                            aligned.payload["payload"]["proof"]["target_declaration"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(|decl| format!("decl:{decl}"))
                        })
                    })
                    .unwrap_or_else(|| format!("unit:{raw}"))
            }
            _ => continue,
        };
        keys.insert(key);
    }
    keys
}

/// Recomputes server-authored derived fields on active semantic rows
/// (`structural_completeness` on `proof`, `promotion_status` on `method_pattern`,
/// `certification_status` on `Inference`, `verification_status` on `Transport`,
/// `validity` on `Macro`) without disturbing unrelated objects or identical values.
pub fn refresh_derived_semantic_fields(final_map: &mut BTreeMap<String, MapEditObject>) {
    let mut updates: Vec<(String, &'static str, &'static str)> = Vec::new();
    for (id, o) in final_map.iter() {
        if !active(o) {
            continue;
        }
        let p = &o.payload["payload"];
        match o.kind.as_str() {
            "SemanticEntity" => match p["semantic_kind"].as_str() {
                Some("proof") => {
                    let desired = derive_proof_completeness(final_map, &p["proof"]);
                    if p["structural_completeness"].as_str() != Some(desired) {
                        updates.push((id.clone(), "structural_completeness", desired));
                    }
                }
                Some("method_pattern") => {
                    let refs = strings(&p["method_pattern"]["instance_refs"]);
                    let desired = if distinct_method_instance_keys(final_map, &refs).len() >= 2 {
                        "promoted_multi_instance"
                    } else {
                        "candidate_single_instance"
                    };
                    if p["promotion_status"].as_str() != Some(desired) {
                        updates.push((id.clone(), "promotion_status", desired));
                    }
                }
                _ => {}
            },
            "Inference" => {
                let desired = if has_kernel_certificate(final_map, &strings(&p["evidence_refs"])) {
                    "certified"
                } else {
                    "candidate"
                };
                if p["certification_status"].as_str() != Some(desired) {
                    updates.push((id.clone(), "certification_status", desired));
                }
            }
            "Transport" => {
                let refs = strings(&p["rebuild_evidence_refs"]);
                let desired = if has_kernel_certificate(final_map, &refs) {
                    "verified"
                } else if refs.iter().any(|eid| {
                    final_map
                        .get(eid)
                        .filter(|e| active(e) && e.kind == "Evidence")
                        .and_then(|e| e.payload["payload"]["evidence_kind"].as_str())
                        .is_some_and(|k| matches!(k, "computation" | "typecheck"))
                }) {
                    "computation_checked"
                } else {
                    "unverified_candidate"
                };
                if p["verification_status"].as_str() != Some(desired) {
                    updates.push((id.clone(), "verification_status", desired));
                }
            }
            _ => {}
        }
    }
    for (id, field, value) in updates {
        if let Some(o) = final_map.get_mut(&id) {
            o.payload["payload"][field] = json!(value);
        }
    }
    // Pass 2: Macro.validity reads freshly updated Inference/Transport statuses and open debts.
    let mut macro_updates: Vec<(String, &'static str)> = Vec::new();
    for (id, o) in final_map.iter() {
        if o.kind != "Macro" || !active(o) {
            continue;
        }
        let desired = derive_macro_validity(final_map, id, &o.payload["payload"]);
        if o.payload["payload"]["validity"].as_str() != Some(desired) {
            macro_updates.push((id.clone(), desired));
        }
    }
    for (id, value) in macro_updates {
        if let Some(o) = final_map.get_mut(&id) {
            o.payload["payload"]["validity"] = json!(value);
        }
    }
}

fn is_kernel_certificate(obj: &MapEditObject) -> bool {
    active(obj)
        && obj.kind == "Evidence"
        && obj.payload["payload"]["evidence_kind"].as_str() == Some("kernel_certificate")
        && obj.payload["payload"]["verification_tag"].as_str() == Some("lean_kernel_receipt")
}

fn has_kernel_certificate(final_map: &BTreeMap<String, MapEditObject>, ids: &[String]) -> bool {
    ids.iter()
        .any(|eid| final_map.get(eid).is_some_and(is_kernel_certificate))
}

fn state_representation<'a>(
    final_map: &'a BTreeMap<String, MapEditObject>,
    state_id: &str,
) -> Option<&'a str> {
    let st = final_map
        .get(state_id)
        .filter(|o| active(o) && o.kind == "ProofState")?;
    let binding_id = st.payload["payload"]["representation_binding"]
        .as_str()
        .or_else(|| {
            let cid = st.payload["payload"]["context"].as_str()?;
            final_map
                .get(cid)
                .filter(|o| active(o) && o.kind == "ProofContext")?
                .payload["payload"]["representation_binding"]
                .as_str()
        })?;
    final_map
        .get(binding_id)
        .filter(|o| active(o) && o.kind == "RepresentationBinding")?
        .payload["payload"]["representation"]
        .as_str()
}

fn inference_expansion_in_cycle(final_map: &BTreeMap<String, MapEditObject>, start: &str) -> bool {
    let Some(root) = final_map
        .get(start)
        .filter(|o| active(o) && o.kind == "Inference")
    else {
        return false;
    };
    let mut stack = strings(&root.payload["payload"]["expands_to"]);
    let mut visited = BTreeSet::new();
    while let Some(cur) = stack.pop() {
        if cur == start {
            return true;
        }
        if !visited.insert(cur.clone()) {
            continue;
        }
        if let Some(obj) = final_map
            .get(&cur)
            .filter(|o| active(o) && o.kind == "Inference")
        {
            stack.extend(strings(&obj.payload["payload"]["expands_to"]));
        }
    }
    false
}

fn macro_in_cycle(final_map: &BTreeMap<String, MapEditObject>, start: &str) -> bool {
    let mut mac_stack = vec![start.to_owned()];
    let mut visited_mac = BTreeSet::from([start.to_owned()]);
    let mut visited_inf = BTreeSet::new();
    while let Some(mid) = mac_stack.pop() {
        let Some(mac) = final_map
            .get(&mid)
            .filter(|o| active(o) && o.kind == "Macro")
        else {
            continue;
        };
        let mut inf_stack: Vec<String> = mac.payload["payload"]["expansion_refs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["kind"].as_str() == Some("inference"))
            .filter_map(|e| e["id"].as_str().map(str::to_owned))
            .collect();
        while let Some(iid) = inf_stack.pop() {
            if !visited_inf.insert(iid.clone()) {
                continue;
            }
            let Some(inf) = final_map
                .get(&iid)
                .filter(|o| active(o) && o.kind == "Inference")
            else {
                continue;
            };
            let ip = &inf.payload["payload"];
            if let Some(next_mac) = ip["macro_ref"].as_str() {
                if next_mac == start {
                    return true;
                }
                if visited_mac.insert(next_mac.to_owned()) {
                    mac_stack.push(next_mac.to_owned());
                }
            }
            inf_stack.extend(strings(&ip["expands_to"]));
        }
    }
    false
}

fn derive_macro_validity(
    final_map: &BTreeMap<String, MapEditObject>,
    macro_id: &str,
    p: &Value,
) -> &'static str {
    let mut scope_ids = BTreeSet::from([macro_id.to_owned()]);
    let mut frontier: Vec<String> = p["expansion_refs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["id"].as_str().map(str::to_owned))
        .collect();
    while let Some(cur) = frontier.pop() {
        if scope_ids.len() >= 256 || !scope_ids.insert(cur.clone()) {
            continue;
        }
        if let Some(obj) = final_map.get(&cur).filter(|o| active(o)) {
            if obj.kind == "Inference" {
                frontier.extend(strings(&obj.payload["payload"]["expands_to"]));
                if let Some(m) = obj.payload["payload"]["macro_ref"].as_str() {
                    frontier.push(m.to_owned());
                }
            } else if obj.kind == "Macro" {
                frontier.extend(
                    obj.payload["payload"]["expansion_refs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|e| e["id"].as_str().map(str::to_owned)),
                );
            }
        }
    }
    let has_open_debt = final_map.values().any(|o| {
        active(o)
            && o.kind == "Debt"
            && matches!(
                o.payload["payload"]["status"].as_str(),
                Some("open" | "claimed_paid")
            )
            && o.payload["payload"]["attached_to"]
                .as_str()
                .is_some_and(|t| scope_ids.contains(t))
    });
    if has_open_debt {
        return "open_debt";
    }
    if has_kernel_certificate(final_map, &strings(&p["evidence_refs"])) {
        return "verified";
    }
    let exp_refs = p["expansion_refs"].as_array();
    if let Some(entries) = exp_refs
        && !entries.is_empty()
        && entries.iter().all(|e| {
            let Some(eid) = e["id"].as_str() else {
                return false;
            };
            let Some(obj) = final_map.get(eid).filter(|o| active(o)) else {
                return false;
            };
            match e["kind"].as_str() {
                Some("inference") => {
                    obj.payload["payload"]["certification_status"].as_str() == Some("certified")
                }
                Some("transport") => {
                    obj.payload["payload"]["verification_status"].as_str() == Some("verified")
                }
                Some("proof_transition") => has_kernel_certificate(
                    final_map,
                    &strings(&obj.payload["payload"]["evidence_refs"]),
                ),
                Some("evidence") => is_kernel_certificate(obj),
                _ => false,
            }
        })
    {
        return "verified";
    }
    "unverified"
}

fn derive_proof_completeness(
    final_map: &BTreeMap<String, MapEditObject>,
    proof: &Value,
) -> &'static str {
    let transition_ids = strings(&proof["transition_refs"]);
    if transition_ids.is_empty() {
        return "outline_only";
    }
    let Some(root_state) = proof["root_state"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    else {
        return "transition_partial";
    };
    let mut inputs = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    let mut has_active_transition = false;
    let mut has_empty_close = false;
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for tid in &transition_ids {
        let Some(tr) = final_map
            .get(tid)
            .filter(|o| active(o) && o.kind == "ProofTransition")
        else {
            return "transition_partial";
        };
        has_active_transition = true;
        let tp = &tr.payload["payload"];
        let ins = strings(&tp["input_states"]);
        let outs = strings(&tp["output_states"]);
        if tp["transition_kind"].as_str() == Some("close") && outs.is_empty() {
            has_empty_close = true;
        }
        for inp in &ins {
            adj.entry(inp.clone())
                .or_default()
                .extend(outs.iter().cloned());
        }
        inputs.extend(ins);
        outputs.extend(outs);
    }
    if !has_active_transition {
        return "outline_only";
    }
    let is_closed_state = |sid: &str| {
        final_map.get(sid).is_some_and(|o| {
            active(o)
                && o.kind == "ProofState"
                && o.payload["payload"]["state_kind"].as_str() == Some("closed")
        })
    };
    if !inputs.contains(root_state) && !is_closed_state(root_state) {
        return "transition_partial";
    }
    // Any state cycle among the proof's own transitions cannot count as closed.
    let mut color: BTreeMap<&str, u8> = BTreeMap::new();
    fn has_cycle<'a>(
        node: &'a str,
        adj: &'a BTreeMap<String, Vec<String>>,
        color: &mut BTreeMap<&'a str, u8>,
    ) -> bool {
        color.insert(node, 1);
        if let Some(nexts) = adj.get(node) {
            for next in nexts {
                match color.get(next.as_str()).copied().unwrap_or(0) {
                    1 => return true,
                    0 if has_cycle(next.as_str(), adj, color) => return true,
                    _ => {}
                }
            }
        }
        color.insert(node, 2);
        false
    }
    for node in inputs.iter().chain(outputs.iter()) {
        if color.get(node.as_str()).copied().unwrap_or(0) == 0
            && has_cycle(node.as_str(), &adj, &mut color)
        {
            return "transition_partial";
        }
    }
    let leaves: Vec<&String> = outputs.difference(&inputs).collect();
    let leaves_closed = leaves.iter().all(|sid| is_closed_state(sid));
    let terminals_closed = strings(&proof["terminal_state_refs"])
        .iter()
        .all(|sid| is_closed_state(sid));
    if (has_empty_close || !leaves.is_empty()) && leaves_closed && terminals_closed {
        "transition_closed"
    } else {
        "transition_partial"
    }
}

/// Returns true when any `output_state` of `tr` can reach one of its own
/// `input_states` through active `ProofTransition` edges in `final_map`.
fn proof_transition_in_cycle(
    final_map: &BTreeMap<String, MapEditObject>,
    tr: &MapEditObject,
) -> bool {
    let tp = &tr.payload["payload"];
    let targets: BTreeSet<String> = strings(&tp["input_states"]).into_iter().collect();
    if targets.is_empty() {
        return false;
    }
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for o in final_map
        .values()
        .filter(|o| active(o) && o.kind == "ProofTransition")
    {
        let op = &o.payload["payload"];
        let outs = strings(&op["output_states"]);
        for inp in strings(&op["input_states"]) {
            adj.entry(inp).or_default().extend(outs.iter().cloned());
        }
    }
    let mut visited = BTreeSet::new();
    let mut stack = strings(&tp["output_states"]);
    while let Some(state) = stack.pop() {
        if targets.contains(&state) {
            return true;
        }
        if !visited.insert(state.clone()) {
            continue;
        }
        if let Some(nexts) = adj.get(&state) {
            stack.extend(nexts.iter().cloned());
        }
    }
    false
}

/// Is `unit` the anchor or inside the anchor's subtree (parent chain)?
pub fn scope_covers(
    final_map: &BTreeMap<String, MapEditObject>,
    scope: &MapEditObject,
    unit: &str,
) -> bool {
    let Some(anchor) = scope.payload["payload"]["anchor_unit"].as_str() else {
        return false;
    };
    let mut seen = BTreeSet::new();
    let mut current = Some(unit.to_owned());
    while let Some(id) = current {
        if id == anchor {
            return true;
        }
        if !seen.insert(id.clone()) {
            return false;
        }
        current = final_map
            .get(&id)
            .and_then(|o| o.payload["payload"]["parent_unit"].as_str())
            .map(str::to_owned);
    }
    false
}

/// Non-blocking review item (S5.2): `level` is `warn` or `info`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewItem {
    pub level: &'static str,
    pub code: &'static str,
    pub object_id: String,
    pub message: String,
}

/// Review items of the objects in `own` (this proposal's semantic objects)
/// over the final graph. Never blocks.
pub fn review_items(
    final_map: &BTreeMap<String, MapEditObject>,
    own: &BTreeSet<String>,
    target_object: Option<&str>,
) -> Vec<ReviewItem> {
    let mut out = vec![];
    let mut item = |level, code, id: &str, message: String| {
        out.push(ReviewItem {
            level,
            code,
            object_id: id.to_owned(),
            message,
        })
    };
    let mine: Vec<&MapEditObject> = own
        .iter()
        .filter_map(|id| final_map.get(id))
        .filter(|o| active(o) && is_semantic_kind(&o.kind))
        .collect();
    for o in &mine {
        let id = o.object_id.as_str();
        let p = &o.payload["payload"];
        match o.kind.as_str() {
            "Alignment" => {
                let relation = p["relation"].as_str().unwrap_or_default();
                let lost = p["lost_information"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
                let params = p["parameter_map"].as_array().is_some_and(|v| !v.is_empty());
                if matches!(relation, "specializes" | "generalizes") && !params && !lost {
                    item(
                        "warn",
                        "relation_detail_missing",
                        id,
                        "特例 / 推广没有写参数对照或对不上的部分".into(),
                    );
                }
                if relation == "overlaps_with" && !lost {
                    item(
                        "warn",
                        "overlap_scope_missing",
                        id,
                        "部分重合却没有写对不上的部分".into(),
                    );
                }
                let needs_certificate = matches!(
                    relation,
                    "specializes"
                        | "generalizes"
                        | "logically_equivalent"
                        | "definitionally_equivalent"
                        | "exact_realization"
                );
                let has_debt = p["required_assumptions"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|a| a["debt"].is_string()))
                    || final_map.values().any(|d| {
                        d.kind == "Debt"
                            && active(d)
                            && d.payload["payload"]["attached_to"] == json!(id)
                    });
                if needs_certificate && !has_debt {
                    item(
                        "warn",
                        "certificate_debt_suggested",
                        id,
                        "这种关系需要证明两边确实相符，建议补一笔对齐账".into(),
                    );
                }
                match p["source_context"]["dialect_scope"].as_str() {
                    Some(scope) => {
                        if let Some(src_scope) = p["source"]["dialect_scope"].as_str() {
                            if !scope_is_ancestor_or_self(final_map, src_scope, scope) {
                                item(
                                    "warn",
                                    "dialect_scope_mismatch",
                                    id,
                                    "引用的约定卡不是来源局部符号所在约定卡或其子域".into(),
                                );
                            }
                        } else if let Some(source) = p["source"].as_str()
                            && final_map
                                .get(source)
                                .is_some_and(|o| o.kind == "SourceSemanticUnit")
                            && final_map
                                .get(scope)
                                .is_some_and(|s| !scope_covers(final_map, s, source))
                        {
                            item(
                                "warn",
                                "dialect_scope_mismatch",
                                id,
                                "引用的约定卡不覆盖这条对齐线的来源单元".into(),
                            );
                        }
                    }
                    None if p["source_context"]["home_theory"].is_string() => {}
                    None => item(
                        "info",
                        "uncontextualized",
                        id,
                        "这条对齐线没有挂约定卡".into(),
                    ),
                }
                let pair = (p["source"].clone(), p["target"].clone());
                if final_map.values().any(|other| {
                    other.object_id != id
                        && other.kind == "Alignment"
                        && active(other)
                        && (
                            other.payload["payload"]["source"].clone(),
                            other.payload["payload"]["target"].clone(),
                        ) == pair
                }) {
                    item(
                        "warn",
                        "duplicate_alignment",
                        id,
                        "同一来源单元对同一共享对象已有另一条活动对齐线".into(),
                    );
                }
                let target_branch_count = p["target"]
                    .as_str()
                    .and_then(|tid| final_map.get(tid))
                    .filter(|t| active(t))
                    .map(|t| entity_branch_ids(t).len())
                    .unwrap_or(0);
                let explicit_branches = p["target_branches"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
                if target_branch_count >= 2
                    && matches!(
                        relation,
                        "expresses"
                            | "logically_equivalent"
                            | "definitionally_equivalent"
                            | "exact_realization"
                    )
                    && !explicit_branches
                    && !lost
                {
                    item(
                        "warn",
                        "branch_coverage_unspecified",
                        id,
                        "目标共享对象含多个分支（可能含退化边界），请用 target_branches 标明覆盖的分支，或用 lost_information 说明未覆盖分支".into(),
                    );
                }
            }
            "DialectScope" => {
                if p["conventions"].as_array().is_some_and(|c| {
                    c.iter().any(|c| {
                        matches!(
                            c["explicitness"].as_str(),
                            Some("inferred" | "conventional")
                        )
                    })
                }) {
                    item(
                        "info",
                        "inferred_convention",
                        id,
                        "约定卡里有推断出来的约定，对齐时不会自动视为已确认".into(),
                    );
                }
            }
            "SemanticEntity" => {
                let mut body = vec![];
                for key in [
                    "declaration",
                    "problem_schema",
                    "mathematical_object",
                    "proof",
                    "method_pattern",
                ] {
                    collect_texts(&p[key], &mut body);
                }
                let hits = book_local_references(&body);
                if !hits.is_empty() {
                    item(
                        "warn",
                        "book_local_numbering",
                        id,
                        format!(
                            "共享对象正文里有书内编号：{}；跨书共享对象应把被引用的数学内容自包含写出，书内编号只留在来源单元、约定卡或对齐线说明里",
                            quoted(&hits)
                        ),
                    );
                }
                let formula_less: Vec<&str> = p["declaration"]["branches"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| !has_math(b["conclusion"]["text"].as_str().unwrap_or_default()))
                    .map(|b| b["branch_id"].as_str().unwrap_or("?"))
                    .collect();
                if !formula_less.is_empty() {
                    item(
                        "warn",
                        "branch_conclusion_without_formula",
                        id,
                        format!(
                            "分支 {} 的结论里没有数学式；分支结论应是实质数学命题，若这是本定理不覆盖的情形，请只写进 exclusions",
                            formula_less.join("、")
                        ),
                    );
                }
                if p["mathlib_baseline"]["decl"].is_string()
                    && p["mathlib_baseline"]["status"] == "unchecked"
                {
                    item(
                        "info",
                        "mathlib_baseline_unchecked",
                        id,
                        "写了 mathlib 名称但尚未核对；接受后可在审核页「重新核对 mathlib 名称」"
                            .into(),
                    );
                }
                let missing = missing_label_langs(p);
                if !missing.is_empty() {
                    item(
                        "warn",
                        "label_lang_missing",
                        id,
                        format!(
                            "共享对象缺少{}名称；preferred_labels 需同时写 zh 和 en，不论材料用什么语言",
                            missing.join("、")
                        ),
                    );
                }
                let kind = p["semantic_kind"].as_str().unwrap_or_default();
                let same_kind = |other: &&MapEditObject| {
                    other.object_id != id
                        && other.kind == "SemanticEntity"
                        && active(other)
                        && other.payload["payload"]["semantic_kind"] == p["semantic_kind"]
                };
                if matches!(kind, "theory" | "concept") {
                    let keys = name_keys(p);
                    let clashes: Vec<&str> = final_map
                        .values()
                        .filter(same_kind)
                        .filter(|other| {
                            name_keys(&other.payload["payload"])
                                .iter()
                                .any(|k| keys.contains(k))
                        })
                        .map(|other| other.object_id.as_str())
                        .collect();
                    if !clashes.is_empty() {
                        item(
                            "warn",
                            "possible_duplicate_name",
                            id,
                            format!(
                                "名称或别名与已有的同类对象相同：{}；如果是同一个，请复用已有对象",
                                clashes.join("、")
                            ),
                        );
                    }
                }
                if matches!(kind, "concept" | "declaration" | "mathematical_object")
                    && let Some(decl) = p["mathlib_baseline"]["decl"]
                        .as_str()
                        .map(str::trim)
                        .filter(|d| !d.is_empty())
                {
                    let clashes: Vec<&str> = final_map
                        .values()
                        .filter(same_kind)
                        .filter(|other| {
                            other.payload["payload"]["mathlib_baseline"]["decl"]
                                .as_str()
                                .map(str::trim)
                                == Some(decl)
                        })
                        .map(|other| other.object_id.as_str())
                        .collect();
                    if !clashes.is_empty() {
                        item(
                            "warn",
                            "duplicate_mathlib_decl",
                            id,
                            format!(
                                "mathlib 名称 {decl} 已被同类对象使用：{}；如果是同一个，请复用已有对象",
                                clashes.join("、")
                            ),
                        );
                    }
                }
                if kind == "method_pattern" {
                    let refs = strings(&p["method_pattern"]["instance_refs"]);
                    if distinct_method_instance_keys(final_map, &refs).len() < 2 {
                        item(
                            "warn",
                            "single_instance_method_pattern",
                            id,
                            "该方法模式目前仅覆盖 1 个独立实例，暂保持候选态（candidate_single_instance）；补充至少 1 个不同定理或习题的实例后将自动升格".into(),
                        );
                    }
                }
                if p["semantic_kind"] == "theory" {
                    let aliases = p["aliases"].as_array().map_or(0, Vec::len);
                    if aliases == 0 {
                        item(
                            "info",
                            "theory_aliases_missing",
                            id,
                            "理论没有写检索同义词（aliases），后续按中英文别称搜索可能不容易找到它"
                                .into(),
                        );
                    }
                    let names: Vec<&str> = p["preferred_labels"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|l| l["label"].as_str())
                        .chain(p["plain_label"].as_str())
                        .collect();
                    let formula_like = names.iter().any(|name| {
                        ["=", "＝", "$", "\\", "≤", "≥", "<", ">"]
                            .iter()
                            .any(|mark| name.contains(mark))
                    });
                    if formula_like {
                        item(
                            "warn",
                            "theory_name_too_specific",
                            id,
                            "理论名称里带有具体算式或公式符号；理论应按一类专题命名（如「线性递推数列」），不要写具体式子".into(),
                        );
                    }
                }
            }
            "RepresentationCore" => {
                let mut body = vec![];
                collect_texts(&p["carrier"], &mut body);
                collect_texts(&p["operations"], &mut body);
                collect_texts(&p["invariants_and_domain"], &mut body);
                let hits = book_local_references(&body);
                if !hits.is_empty() {
                    item(
                        "warn",
                        "book_local_numbering",
                        id,
                        format!(
                            "表示核正文里有书内编号：{}；共享表示应把被引用的数学内容自包含写出",
                            quoted(&hits)
                        ),
                    );
                }
                if p["mathlib_baseline"]["decl"].is_string()
                    && p["mathlib_baseline"]["status"] == "unchecked"
                {
                    item(
                        "info",
                        "mathlib_baseline_unchecked",
                        id,
                        "写了 mathlib 名称但尚未核对；接受后可在审核页「重新核对 mathlib 名称」"
                            .into(),
                    );
                }
                let missing = missing_label_langs(p);
                if !missing.is_empty() {
                    item(
                        "warn",
                        "label_lang_missing",
                        id,
                        format!(
                            "表示核缺少{}名称；preferred_labels 需同时写 zh 和 en，不论材料用什么语言",
                            missing.join("、")
                        ),
                    );
                }
                let keys = name_keys(p);
                let clashes: Vec<&str> = final_map
                    .values()
                    .filter(|other| {
                        other.object_id != id && other.kind == "RepresentationCore" && active(other)
                    })
                    .filter(|other| {
                        name_keys(&other.payload["payload"])
                            .iter()
                            .any(|k| keys.contains(k))
                    })
                    .map(|other| other.object_id.as_str())
                    .collect();
                if !clashes.is_empty() {
                    item(
                        "warn",
                        "possible_duplicate_name",
                        id,
                        format!(
                            "名称或别名与已有的表示核相同：{}；如果是同一个，请复用已有表示核",
                            clashes.join("、")
                        ),
                    );
                }
            }
            "RepresentationBinding" => {
                let plain: Vec<&str> = p["symbol_map"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| !has_math(m["target_expr"]["text"].as_str().unwrap_or_default()))
                    .map(|m| m["local_symbol"].as_str().unwrap_or("?"))
                    .collect();
                if !plain.is_empty() {
                    item(
                        "warn",
                        "target_expr_not_math",
                        id,
                        format!(
                            "符号 {} 的目标表达式里没有数学式；target_expr 应写成目标表示核载体中的数学表达式（如 $F \\in R[[X]]$），不要只写名词",
                            plain.join("、")
                        ),
                    );
                }
                let pair = (p["dialect_scope"].clone(), p["representation"].clone());
                if final_map.values().any(|other| {
                    other.object_id != id
                        && other.kind == "RepresentationBinding"
                        && active(other)
                        && (
                            other.payload["payload"]["dialect_scope"].clone(),
                            other.payload["payload"]["representation"].clone(),
                        ) == pair
                }) {
                    item(
                        "warn",
                        "duplicate_representation_binding",
                        id,
                        "同一张约定卡对同一表示核已有另一条活动表示绑定".into(),
                    );
                }
            }
            "ProofContext" => {
                if let Some(hash) = p["effective_context_hash"].as_str() {
                    let clashes: Vec<&str> = final_map
                        .values()
                        .filter(|other| {
                            other.object_id != id
                                && other.kind == "ProofContext"
                                && active(other)
                                && other.payload["payload"]["effective_context_hash"].as_str()
                                    == Some(hash)
                        })
                        .map(|other| other.object_id.as_str())
                        .collect();
                    if !clashes.is_empty() {
                        item(
                            "warn",
                            "duplicate_proof_context",
                            id,
                            format!(
                                "该证明上下文与已有上下文有效哈希（{hash}）完全一致：{}；建议直接复用已有上下文",
                                clashes.join("、")
                            ),
                        );
                    }
                }
                if p["introduced_assumptions"].as_array().is_some_and(|list| {
                    list.iter().any(|a| {
                        matches!(
                            a["explicitness"].as_str(),
                            Some("inferred" | "conventional")
                        )
                    })
                }) {
                    item(
                        "info",
                        "inferred_assumption",
                        id,
                        "证明上下文含推断或惯例假设，不会自动视为已确认前提".into(),
                    );
                }
            }
            "ProofTransition" if proof_transition_in_cycle(final_map, o) => {
                item(
                    "warn",
                    "proof_transition_cycle",
                    id,
                    "该证明过渡位于状态环路中（输出状态可回到输入状态），请核对是否存在循环论证"
                        .into(),
                );
            }
            "Evidence" => match p["verification_tag"].as_str() {
                Some("unverified_witness") => item(
                    "info",
                    "unverified_witness",
                    id,
                    "该反例未绑定本地计算/内核回执，标记为未校验的手工见证".into(),
                ),
                Some("non_proof_analysis") => item(
                    "info",
                    "non_proof_evidence",
                    id,
                    "该证据为 llm_analysis，仅作分析说明，不是证明或证书".into(),
                ),
                _ => {}
            },
            _ => {}
        }
    }
    if let Some(target) = target_object {
        let entities: Vec<&&MapEditObject> = mine
            .iter()
            .filter(|o| matches!(o.kind.as_str(), "SemanticEntity" | "RepresentationCore"))
            .collect();
        // One target plus its context (theory / concept / definition it
        // uses). More unrelated shared objects → organisational hint.
        let context: BTreeSet<String> = final_map
            .get(target)
            .map(entity_dependencies)
            .unwrap_or_default()
            .into_iter()
            .collect();
        // A RepresentationCore encoding the target itself (or an object in the
        // target's direct context) belongs to the target's representation bundle,
        // together with its own dependencies (e.g. its home theory).
        let bundle: BTreeSet<String> = entities
            .iter()
            .filter(|o| {
                o.kind == "RepresentationCore"
                    && o.payload["payload"]["represented_object"]
                        .as_str()
                        .is_some_and(|rep| rep == target || context.contains(rep))
            })
            .flat_map(|o| {
                entity_dependencies(o)
                    .into_iter()
                    .chain(std::iter::once(o.object_id.clone()))
            })
            .collect();
        let extra = entities
            .iter()
            .filter(|o| o.object_id != target && !context.contains(&o.object_id))
            .filter(|o| {
                // Context may also be a dependency of the context.
                !entities.iter().any(|c| {
                    context.contains(&c.object_id) && entity_dependencies(c).contains(&o.object_id)
                })
            })
            .filter(|o| !bundle.contains(&o.object_id))
            .count();
        if extra > 0 {
            item(
                "info",
                "multi_target_change_set",
                target,
                format!(
                    "这个提案除了目标对象还带了 {extra} 个无直接关系的共享对象，建议拆成多个提案"
                ),
            );
        }
    }
    out
}

/// Every string under a `text` key of `value`: the structured texts
/// (statement, branch conclusion, guard predicate, carrier…) of a payload.
fn collect_texts<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                match (key.as_str(), child) {
                    ("text", Value::String(text)) => out.push(text),
                    _ => collect_texts(child, out),
                }
            }
        }
        Value::Array(values) => values.iter().for_each(|v| collect_texts(v, out)),
        _ => {}
    }
}

/// Whether a structured text contains a formula (TeX delimiters).
fn has_math(text: &str) -> bool {
    ["$", "\\(", "\\[", "\\begin"]
        .iter()
        .any(|mark| text.contains(mark))
}

/// Words that, followed by a number, cite a book-internal numbered item.
const NUMBERED_ITEM_WORDS: [&str; 22] = [
    "关系式",
    "关系",
    "公式",
    "方程",
    "等式",
    "式",
    "定理",
    "引理",
    "命题",
    "推论",
    "定义",
    "例题",
    "例",
    "习题",
    "Theorem",
    "Lemma",
    "Proposition",
    "Corollary",
    "Definition",
    "Example",
    "Exercise",
    "Eq.",
];

/// Book-internal numbering in self-contained texts (skill §4.2 S2 rule 3):
/// a bare parenthesised number such as `(83)` / `（80）` that is not a
/// function argument or superscript, and numbered items such as `定理 8`.
/// Returns the distinct hits in order of appearance.
fn book_local_references(texts: &[&str]) -> Vec<String> {
    let mut hits: Vec<String> = vec![];
    let mut push = |hit: String| {
        if !hits.contains(&hit) {
            hits.push(hit);
        }
    };
    for text in texts {
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if matches!(chars[i], '(' | '（') {
                let preceding = chars[..i].iter().rev().find(|c| !c.is_whitespace());
                let argument = preceding.is_some_and(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '_' | '^' | '\\' | '{' | '}' | ')' | ']')
                });
                let mut j = i + 1;
                while j < chars.len() && chars[j] == ' ' {
                    j += 1;
                }
                let digits_start = j;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                let digits = j - digits_start;
                while j < chars.len() && chars[j] == ' ' {
                    j += 1;
                }
                if !argument
                    && (1..=3).contains(&digits)
                    && j < chars.len()
                    && matches!(chars[j], ')' | '）')
                {
                    push(chars[i..=j].iter().collect());
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        for word in NUMBERED_ITEM_WORDS {
            let mut rest = *text;
            while let Some(at) = rest.find(word) {
                let after = &rest[at + word.len()..];
                let trimmed = after.trim_start();
                let number: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
                // `式 (83)` is already reported as `(83)`; ASCII words must
                // start a word so that `Theorem` does not match inside names.
                let before = rest[..at].chars().next_back();
                let word_start = if word.is_ascii() {
                    before.is_none_or(|c| !c.is_ascii_alphanumeric())
                } else {
                    // `关系式` / `公式` / `方程式` / `等式` are reported once, by the longer word.
                    word != "式" || !before.is_some_and(|c| matches!(c, '系' | '公' | '程' | '等'))
                };
                if !number.is_empty() && word_start {
                    push(format!("{word} {number}"));
                }
                rest = after;
            }
        }
    }
    hits
}

fn quoted(hits: &[String]) -> String {
    hits.iter()
        .take(4)
        .map(|hit| format!("「{hit}」"))
        .collect::<Vec<_>>()
        .join("")
}

/// Languages every shared object names itself in (contract S2.2).
const REQUIRED_LABEL_LANGS: [(&str, &str); 2] = [("zh", "中文"), ("en", "英文")];

fn missing_label_langs(p: &Value) -> Vec<&'static str> {
    let langs: BTreeSet<&str> = p["preferred_labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["label"].as_str().is_some_and(|s| !s.trim().is_empty()))
        .filter_map(|l| l["lang"].as_str())
        .collect();
    REQUIRED_LABEL_LANGS
        .iter()
        .filter(|(lang, _)| !langs.contains(lang))
        .map(|(_, name)| *name)
        .collect()
}

/// Preferred labels and aliases, folded so that width, case, spaces and
/// punctuation do not tell two names apart.
fn name_keys(p: &Value) -> BTreeSet<String> {
    p["preferred_labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["label"].as_str())
        .chain(
            p["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .map(name_key)
        .filter(|k| !k.is_empty())
        .collect()
}

/// Same folding as workspace search (`mathscape-query` `search::normalize`):
/// width, case, whitespace and punctuation are ignored; math marks such as
/// `/`, `+`, `=` stay significant.
fn name_key(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .filter(|&c| !name_char_ignorable(c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn name_char_ignorable(c: char) -> bool {
    if c.is_whitespace() || c.is_control() {
        return true;
    }
    if c.is_ascii() {
        return c.is_ascii_punctuation() && !".^_+=<>*/'|".contains(c);
    }
    matches!(c,
        '\u{00B7}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205E}'
        | '\u{3001}'..='\u{3006}'
        | '\u{3008}'..='\u{301F}'
        | '\u{30FB}'
        | '\u{FE10}'..='\u{FE6F}'
        | '\u{FF61}'..='\u{FF65}'
    )
}

/// 一个待核对的 mathlib 名称：共享对象 id、当前 revision、名称。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaselineCandidate {
    pub object_id: String,
    pub revision: String,
    pub decl: String,
    pub current: MathlibBaseline,
}

/// 地图里所有写了 mathlib 名称、仍有效的共享对象或表示核。
pub fn baseline_candidates(snapshot: &MapEditSnapshot) -> Vec<BaselineCandidate> {
    snapshot
        .objects
        .iter()
        .filter(|o| {
            matches!(o.kind.as_str(), "SemanticEntity" | "RepresentationCore")
                && o.lifecycle == "active"
        })
        .filter_map(|o| {
            let baseline = if o.kind == "RepresentationCore" {
                semantic::<RepresentationCore>(o)
                    .ok()?
                    .draft
                    .mathlib_baseline?
            } else {
                semantic::<SemanticEntity>(o).ok()?.draft.mathlib_baseline?
            };
            let decl = baseline.decl.clone()?;
            Some(BaselineCandidate {
                object_id: o.object_id.clone(),
                revision: o.revision.clone(),
                decl,
                current: baseline,
            })
        })
        .collect()
}

/// 把查找结果编成 `RecordMathlibBaseline` 操作。结果和当前记录完全一样的
/// 对象跳过（不制造空修订）。`lookup` 里没有的名称视为没查（保持原样）。
pub fn baseline_operations(
    candidates: &[BaselineCandidate],
    lookup: &BTreeMap<String, Option<(String, String)>>,
    profile_id: &str,
    mathlib_version: &str,
    method: BaselineCheckMethod,
) -> Vec<UserChangeOperation> {
    candidates
        .iter()
        .filter_map(|candidate| {
            let found = lookup.get(&candidate.decl)?;
            let (status, module, location) = match found {
                Some((module, location)) => (
                    BaselineStatus::Confirmed,
                    Some(module.clone()),
                    Some(location.clone()),
                ),
                None => (BaselineStatus::NotFound, None, None),
            };
            let check = BaselineCheck {
                mathlib_version: mathlib_version.to_owned(),
                profile_id: profile_id.to_owned(),
                method,
                module,
                location,
            };
            if candidate.current.status == status
                && candidate.current.checked.as_ref() == Some(&check)
            {
                return None;
            }
            Some(UserChangeOperation::RecordMathlibBaseline {
                object_id: candidate.object_id.clone(),
                expected_revision: candidate.revision.clone(),
                outcome: BaselineCheckOutcome { status, check },
            })
        })
        .collect()
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn name_key_folds_like_search_and_keeps_math_marks() {
        assert_eq!(name_key("Cauchy–Schwarz"), name_key("cauchy-schwarz"));
        assert_eq!(
            name_key("Cauchy—Schwarz 不等式"),
            name_key("ＣＡＵＣＨＹ　SCHWARZ不等式")
        );
        assert_eq!(name_key("《线性递推》"), name_key("线性递推"));
        assert_ne!(name_key("ℤ/nℤ"), name_key("ℤnℤ"));
        assert_ne!(name_key("a+b"), name_key("ab"));
    }

    #[test]
    fn only_exact_zh_and_en_count_as_label_languages() {
        let labels = |a: &str, b: &str| {
            json!({ "preferred_labels": [
                { "lang": a, "label": "x" }, { "lang": b, "label": "y" }
            ] })
        };
        assert!(missing_label_langs(&labels("zh", "en")).is_empty());
        assert_eq!(missing_label_langs(&labels("zh-CN", "en")), vec!["中文"]);
        assert_eq!(missing_label_langs(&labels("zh", "en-US")), vec!["英文"]);
    }

    #[test]
    fn representation_core_for_target_or_its_concept_is_not_extra_target() {
        let obj = |id: &str, kind: &str, payload: Value| MapEditObject {
            object_id: id.to_owned(),
            revision: "sha256:rev".to_owned(),
            kind: kind.to_owned(),
            lifecycle: "active".to_owned(),
            payload: json!({ "payload_kind": kind, "payload": payload }),
            endpoints: vec![],
        };
        let bilingual = json!([
            { "lang": "zh", "label": "名称" },
            { "lang": "en", "label": "Name" }
        ]);
        let mut final_map = BTreeMap::from([
            (
                "e.theory".to_owned(),
                obj(
                    "e.theory",
                    "SemanticEntity",
                    json!({
                        "semantic_kind": "theory",
                        "preferred_labels": bilingual,
                        "aliases": ["a", "b"]
                    }),
                ),
            ),
            (
                "e.concept".to_owned(),
                obj(
                    "e.concept",
                    "SemanticEntity",
                    json!({
                        "semantic_kind": "concept",
                        "home_theory": "e.theory",
                        "preferred_labels": bilingual
                    }),
                ),
            ),
            (
                "e.thm".to_owned(),
                obj(
                    "e.thm",
                    "SemanticEntity",
                    json!({
                        "semantic_kind": "declaration",
                        "home_theory": "e.theory",
                        "preferred_labels": bilingual,
                        "declaration": {
                            "declaration_kind": "theorem",
                            "concept": "e.concept",
                            "statement": { "text": "$f(x)$" }
                        }
                    }),
                ),
            ),
            (
                "r.fps".to_owned(),
                obj(
                    "r.fps",
                    "RepresentationCore",
                    json!({
                        "home_theory": "e.theory",
                        "preferred_labels": bilingual,
                        "represented_object": "e.concept",
                        "carrier": { "text": "$R[[X]]$" }
                    }),
                ),
            ),
        ]);
        let own = BTreeSet::from([
            "e.concept".to_owned(),
            "e.thm".to_owned(),
            "r.fps".to_owned(),
        ]);
        let items = review_items(&final_map, &own, Some("e.thm"));
        assert!(
            items.iter().all(|i| i.code != "multi_target_change_set"),
            "unexpected multi_target_change_set when r.fps represents target's concept: {items:?}"
        );

        // An unrelated RepresentationCore (not representing target or its context) still triggers the hint.
        final_map.insert(
            "r.unrelated".to_owned(),
            obj(
                "r.unrelated",
                "RepresentationCore",
                json!({
                    "home_theory": "e.theory",
                    "preferred_labels": bilingual,
                    "carrier": { "text": "$\\mathbb{C}$" }
                }),
            ),
        );
        // The core's own home theory, created in the same change set, belongs to the bundle too.
        final_map.insert(
            "e.fps_theory".to_owned(),
            obj(
                "e.fps_theory",
                "SemanticEntity",
                json!({
                    "semantic_kind": "theory",
                    "preferred_labels": [
                        { "lang": "zh", "label": "形式幂级数" },
                        { "lang": "en", "label": "Formal power series" }
                    ],
                    "aliases": ["FPS", "R[[X]]"]
                }),
            ),
        );
        final_map.get_mut("r.fps").unwrap().payload["payload"]["home_theory"] =
            json!("e.fps_theory");
        let mut own = own;
        own.insert("e.fps_theory".to_owned());
        let items = review_items(&final_map, &own, Some("e.thm"));
        assert!(
            items.iter().all(|i| i.code != "multi_target_change_set"),
            "unexpected multi_target_change_set when r.fps lives in its own new theory: {items:?}"
        );

        let mut own_with_unrelated = own;
        own_with_unrelated.insert("r.unrelated".to_owned());
        let items2 = review_items(&final_map, &own_with_unrelated, Some("e.thm"));
        assert!(
            items2.iter().any(|i| i.code == "multi_target_change_set"),
            "expected multi_target_change_set for unrelated RepresentationCore: {items2:?}"
        );
    }

    fn review_obj(id: &str, kind: &str, payload: Value) -> MapEditObject {
        MapEditObject {
            object_id: id.to_owned(),
            revision: "sha256:rev".to_owned(),
            kind: kind.to_owned(),
            lifecycle: "active".to_owned(),
            payload: json!({ "payload_kind": kind, "payload": payload }),
            endpoints: vec![],
        }
    }

    fn codes_of(items: &[ReviewItem], id: &str) -> Vec<&'static str> {
        items
            .iter()
            .filter(|i| i.object_id == id)
            .map(|i| i.code)
            .collect()
    }

    #[test]
    fn book_local_references_skip_function_arguments_and_superscripts() {
        let hits = book_local_references(&[
            "$f(x)=\\frac{b_0+\\dots}{Q(x)}$，其中 $b_j$ 由关系 (83) 确定。",
            "数列满足关系（80）。定理 8 的分式不能直接使用。",
            "$f(1)=0$，$a_{(2)}$，$x^{(3)}$，$(1-x)^{-1}$，$g(12)$。",
            "公式 1 与 Theorem 2 以及 isTheorem3",
        ]);
        assert_eq!(
            hits,
            vec!["(83)", "（80）", "定理 8", "公式 1", "Theorem 2"]
        );
        assert!(
            book_local_references(&["$\\sum_{k\\ge 0} a_k x^k$，对一切 $n \\ge 1$"]).is_empty()
        );
    }

    /// Regression: sandbox change set a8cdc8 (定理 8) v2 — book formula
    /// numbers in a shared declaration, a procedural "branch" and a symbol
    /// mapped to a bare noun all reach the reviewer as targeted review items.
    #[test]
    fn theorem8_proposal_surfaces_self_containment_review_items() {
        let bilingual = json!([
            { "lang": "zh", "label": "线性循环数列的母函数公式" },
            { "lang": "en", "label": "Generating function of a linear recurrent sequence" }
        ]);
        let final_map = BTreeMap::from([
            (
                "e.theorem8".to_owned(),
                review_obj(
                    "e.theorem8",
                    "SemanticEntity",
                    json!({
                        "semantic_kind": "declaration",
                        "home_theory": "e.theory",
                        "preferred_labels": bilingual,
                        "declaration": {
                            "declaration_kind": "theorem",
                            "guards": [
                                { "guard_id": "homogeneous", "predicate": { "text": "递推关系没有与 $a_n$ 无关的自由项。" } },
                                { "guard_id": "nonhomogeneous", "predicate": { "text": "递推关系还有一个不依赖 $a_n$ 的自由项。" } }
                            ],
                            "branches": [
                                { "branch_id": "ordinary_rational_generating_function", "guards": ["homogeneous"],
                                  "assumptions": [ { "text": "数列满足关系 (80)。" } ],
                                  "conclusion": { "text": "$$f(x)=\\frac{b_0+\\dots+b_{k-1}x^{k-1}}{1-c_1x-\\dots-c_kx^k},$$ 其中 $b_0,\\dots,b_{k-1}$ 由关系 (83) 确定。" } },
                                { "branch_id": "free_term_adjustment", "guards": ["nonhomogeneous"],
                                  "conclusion": { "text": "定理 8 的分式不能直接使用；需先把自由项的母函数从整个方程中移出，再确定数列的母函数。" } }
                            ]
                        }
                    }),
                ),
            ),
            (
                "b.representation".to_owned(),
                review_obj(
                    "b.representation",
                    "RepresentationBinding",
                    json!({
                        "dialect_scope": "ds.section6",
                        "representation": "r.fps",
                        "symbol_map": [
                            { "local_symbol": "f(x)", "target_expr": { "text": "$\\sum_{n\\ge 0}a_nx^n$" } },
                            { "local_symbol": "1-c_1x-...-c_kx^k", "target_expr": { "text": "特征多项式" } }
                        ]
                    }),
                ),
            ),
        ]);
        let own = BTreeSet::from(["e.theorem8".to_owned(), "b.representation".to_owned()]);
        let items = review_items(&final_map, &own, Some("e.theorem8"));
        let entity = codes_of(&items, "e.theorem8");
        assert!(entity.contains(&"book_local_numbering"), "{items:?}");
        assert!(
            entity.contains(&"branch_conclusion_without_formula"),
            "{items:?}"
        );
        let numbering = items
            .iter()
            .find(|i| i.code == "book_local_numbering")
            .unwrap();
        for hit in ["「(80)」", "「(83)」", "「定理 8」"] {
            assert!(numbering.message.contains(hit), "{}", numbering.message);
        }
        let branch = items
            .iter()
            .find(|i| i.code == "branch_conclusion_without_formula")
            .unwrap();
        assert!(branch.message.contains("free_term_adjustment"));
        assert!(
            !branch
                .message
                .contains("ordinary_rational_generating_function")
        );
        let binding = items
            .iter()
            .find(|i| i.object_id == "b.representation" && i.code == "target_expr_not_math")
            .expect("target_expr_not_math");
        assert!(binding.message.contains("1-c_1x-...-c_kx^k"));
        assert!(!binding.message.contains("f(x)"));
    }

    #[test]
    fn self_contained_objects_get_no_self_containment_items() {
        let final_map = BTreeMap::from([(
            "e.thm".to_owned(),
            review_obj(
                "e.thm",
                "SemanticEntity",
                json!({
                    "semantic_kind": "declaration",
                    "home_theory": "e.theory",
                    "preferred_labels": [
                        { "lang": "zh", "label": "几何和" }, { "lang": "en", "label": "Geometric sum" }
                    ],
                    "declaration": {
                        "declaration_kind": "theorem",
                        "branches": [
                            { "branch_id": "regular", "conclusion": { "text": "$\\sum_{k<N} x^k = \\frac{1-x^N}{1-x}$" } },
                            { "branch_id": "degenerate", "conclusion": { "text": "$\\sum_{k<N} 1^k = N$" } }
                        ]
                    }
                }),
            ),
        )]);
        let items = review_items(
            &final_map,
            &BTreeSet::from(["e.thm".to_owned()]),
            Some("e.thm"),
        );
        let codes = codes_of(&items, "e.thm");
        assert!(!codes.contains(&"book_local_numbering"), "{items:?}");
        assert!(
            !codes.contains(&"branch_conclusion_without_formula"),
            "{items:?}"
        );
    }
}
