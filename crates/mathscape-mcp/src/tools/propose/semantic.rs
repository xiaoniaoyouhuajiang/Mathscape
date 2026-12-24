//! Semantic-layer items of `propose_changes`
//! (docs/semantic-write-contract.md S4–S5).
//!
//! Only deterministic checks block. The Agent may stage shared objects,
//! alignments, map debts and dialect scopes, edit them within a whitelist
//! and propose retiring them; it can never author user-only or server-only
//! state (reviewed alignments, paid / waived debts, confirmed mathlib
//! baselines, trust).
use std::collections::{BTreeMap, BTreeSet};

use mathscape_domain::{
    AlignmentChanges, AlignmentDraft, AlignmentRelation, DebtChanges, DebtDraft,
    DialectScopeChanges, DialectScopeDraft, EvidenceChanges, EvidenceDraft,
    ExpressionCandidateChanges, ExpressionCandidateDraft, InferenceChanges, InferenceDraft,
    MacroChanges, MacroDraft, MapEditObject, MapEditSnapshot, OperationalProfileChanges,
    OperationalProfileDraft, ProofContextDraft, ProofStateDraft, ProofTransitionChanges,
    ProofTransitionDraft, RepresentationBindingChanges, RepresentationBindingDraft,
    RepresentationCoreChanges, RepresentationCoreDraft, SemanticEntityChanges, SemanticEntityDraft,
    TheoryAdapterChanges, TheoryAdapterDraft, TransportChanges, TransportDraft,
    UserChangeOperation,
};
use serde_json::Value;

use super::{Diagnostic, Level, ProposeArgs, ProposedObject};

pub(super) const SEMANTIC_KINDS: [&str; 16] = [
    "semantic_entity",
    "alignment",
    "debt",
    "dialect_scope",
    "representation_core",
    "representation_binding",
    "proof_context",
    "proof_state",
    "proof_transition",
    "expression_candidate",
    "evidence",
    "operational_profile",
    "theory_adapter",
    "inference",
    "transport",
    "macro",
];

pub(super) fn is_semantic(kind: &str) -> bool {
    SEMANTIC_KINDS.contains(&kind)
}

/// Stable-id kind segment of a newly created object (contract S3, S14, S16 & S17).
pub(super) fn id_kind(kind: &str) -> &'static str {
    match kind {
        "semantic_entity" => mathscape_domain::SEMANTIC_ENTITY_ID_KIND,
        "alignment" => mathscape_domain::ALIGNMENT_ID_KIND,
        "debt" => mathscape_domain::DEBT_ID_KIND,
        "representation_core" => mathscape_domain::REPRESENTATION_CORE_ID_KIND,
        "representation_binding" => mathscape_domain::REPRESENTATION_BINDING_ID_KIND,
        "proof_context" => mathscape_domain::PROOF_CONTEXT_ID_KIND,
        "proof_state" => mathscape_domain::PROOF_STATE_ID_KIND,
        "proof_transition" => mathscape_domain::PROOF_TRANSITION_ID_KIND,
        "expression_candidate" => mathscape_domain::EXPRESSION_CANDIDATE_ID_KIND,
        "evidence" => mathscape_domain::EVIDENCE_ID_KIND,
        "operational_profile" => mathscape_domain::OPERATIONAL_PROFILE_ID_KIND,
        "theory_adapter" => mathscape_domain::THEORY_ADAPTER_ID_KIND,
        "inference" => mathscape_domain::INFERENCE_ID_KIND,
        "transport" => mathscape_domain::TRANSPORT_ID_KIND,
        "macro" => mathscape_domain::MACRO_ID_KIND,
        _ => mathscape_domain::DIALECT_SCOPE_ID_KIND,
    }
}

/// Map entity kind of a proposal item kind.
fn entity_kind(kind: &str) -> &'static str {
    match kind {
        "semantic_entity" => "SemanticEntity",
        "alignment" => "Alignment",
        "debt" => "Debt",
        "representation_core" => "RepresentationCore",
        "representation_binding" => "RepresentationBinding",
        "proof_context" => "ProofContext",
        "proof_state" => "ProofState",
        "proof_transition" => "ProofTransition",
        "expression_candidate" => "ExpressionCandidate",
        "evidence" => "Evidence",
        "operational_profile" => "OperationalProfile",
        "theory_adapter" => "TheoryAdapter",
        "inference" => "Inference",
        "transport" => "Transport",
        "macro" => "Macro",
        _ => "DialectScope",
    }
}

/// Keys whose string values (or arrays of strings) are object references
/// in semantic payloads (contract S4.5, S14, S16 & S17).
pub(super) const REFERENCE_KEYS: [&str; 58] = [
    "home_theory",
    "uses_entities",
    "concept",
    "defining_declaration",
    "target_declaration",
    "root_state",
    "transition_refs",
    "terminal_state_refs",
    "method_patterns_used",
    "formal_evidence_refs",
    "inference_refs",
    "instance_refs",
    "uses_representations",
    "macro_refs",
    "represented_object",
    "representation",
    "representation_core",
    "representation_binding",
    "default_profile",
    "operational_profile",
    "theory_adapter",
    "target_theory",
    "supports",
    "target_context",
    "dialect_scope",
    "introduced_at",
    "local_type_candidates",
    "parent_context",
    "proof_context",
    "context",
    "goals",
    "input_states",
    "output_states",
    "expression",
    "evidence_refs",
    "source_unit",
    "source_spans",
    "debt",
    "see_also",
    "attached_to",
    "ref",
    "anchor_unit",
    "introduced_by_unit",
    "parent_scope",
    "conclusion",
    "premises",
    "macro_ref",
    "witness_transition",
    "expands_to",
    "source_representation",
    "target_representation",
    "rebuild_evidence_refs",
    "reverse_evidence_refs",
    "witness_transitions",
    "declaration",
    "method_pattern",
    "transport",
    "reverse_transport",
];

const EDITABLE: [(&str, &[&str]); 14] = [
    (
        "semantic_entity",
        &[
            "preferred_labels",
            "aliases",
            "plain_label",
            "home_theory",
            "conventions",
            "mathlib_baseline",
            "description",
            "uses_entities",
            "exclusions",
            "outline_steps",
            "transition_refs",
            "terminal_state_refs",
            "method_patterns_used",
            "formal_evidence_refs",
            "inference_refs",
            "skeleton_steps",
            "instance_refs",
            "trigger_cues",
            "uses_representations",
            "macro_refs",
        ],
    ),
    (
        "alignment",
        &[
            "relation",
            "source_context",
            "target_context",
            "target_branches",
            "target_guards",
            "theory_adapter",
            "parameter_map",
            "term_index_map",
            "required_assumptions",
            "lost_information",
            "evidence_spans",
            "evidence_refs",
            "status",
            "map_label",
            "plain_note",
        ],
    ),
    (
        "debt",
        &[
            "status",
            "paid_by",
            "obligation",
            "failure_note",
            "payoff_hint",
        ],
    ),
    ("dialect_scope", &["label", "conventions", "local_symbols"]),
    (
        "representation_core",
        &[
            "home_theory",
            "preferred_labels",
            "aliases",
            "plain_label",
            "represented_object",
            "operations",
            "invariants_and_domain",
            "conventions",
            "mathlib_baseline",
            "uses_entities",
            "default_profile",
            "description",
        ],
    ),
    (
        "representation_binding",
        &[
            "symbol_map",
            "theory_adapter",
            "operational_profile",
            "index_and_domain_adaptations",
            "lost_information",
            "evidence_spans",
            "evidence_refs",
            "status",
            "map_label",
            "plain_note",
        ],
    ),
    (
        "proof_transition",
        &[
            "operator_label",
            "used_assumptions",
            "instantiations",
            "used_entities",
            "discharges_assumptions",
            "source_unit",
            "evidence_refs",
            "transport_ref",
            "plain_note",
        ],
    ),
    (
        "expression_candidate",
        &[
            "candidate_status",
            "parsed_ast_artifact",
            "source_spans",
            "symbol_refs",
            "plain_note",
        ],
    ),
    ("evidence", &["summary", "supports", "caveats"]),
    (
        "operational_profile",
        &[
            "label",
            "audience_kind",
            "preferred_operators",
            "cost_notes",
            "task_context",
            "description",
        ],
    ),
    (
        "theory_adapter",
        &[
            "label",
            "symbol_map",
            "assumption_map",
            "required_guards",
            "inverse_guards",
            "preserved_properties",
            "lost_information",
            "exceptions",
            "evidence_refs",
            "plain_note",
        ],
    ),
    (
        "inference",
        &[
            "level",
            "operator_label",
            "macro_ref",
            "witness_transition",
            "expands_to",
            "evidence_refs",
            "plain_note",
        ],
    ),
    (
        "transport",
        &[
            "label",
            "forward_map",
            "reverse_map",
            "source_schema",
            "target_schema",
            "preconditions",
            "preserved_invariants",
            "lost_information",
            "exclusions",
            "rebuild_evidence_refs",
            "reverse_evidence_refs",
            "witness_transitions",
            "plain_note",
        ],
    ),
    (
        "macro",
        &[
            "label",
            "declaration",
            "method_pattern",
            "expansion_refs",
            "trust_boundary_note",
            "trigger_cues",
            "scope",
            "value_notes",
            "evidence_refs",
        ],
    ),
];

fn error(code: &str, message: impl Into<String>, local_ref: &str) -> Diagnostic {
    Diagnostic::error(code, message, Some(local_ref))
}

fn contains_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| k == key || contains_key(v, key)),
        Value::Array(values) => values.iter().any(|v| contains_key(v, key)),
        _ => false,
    }
}

/// Deterministic checks of one semantic item before compilation
/// (S5.1 checks 1, 5, 6, 7, 10 with their own codes).
pub(super) fn precheck(object: &ProposedObject, snapshot: &MapEditSnapshot) -> Vec<Diagnostic> {
    let lr = object.local_ref.as_str();
    let mut out = vec![];
    if !matches!(object.op.as_str(), "create" | "edit" | "retire") {
        out.push(error(
            "operation_not_supported",
            "semantic items support create, edit and retire",
            lr,
        ));
        return out;
    }
    if object.op == "edit" && matches!(object.kind.as_str(), "proof_context" | "proof_state") {
        out.push(error(
            "operation_not_supported",
            format!(
                "{} is immutable (only create and retire are supported); propose a new {} instead",
                object.kind, object.kind
            ),
            lr,
        ));
        return out;
    }
    let body = match object.op.as_str() {
        "create" => object.payload.as_ref(),
        "edit" => object.changes.as_ref(),
        _ => None,
    };
    if object.op == "retire" && (object.payload.is_some() || object.changes.is_some()) {
        out.push(error(
            "invalid_arg",
            "retire takes only target_id and expected_revision",
            lr,
        ));
    }
    if matches!(object.op.as_str(), "edit" | "retire")
        && let Some(target) = object.target_id.as_deref()
        && let Some(current) = snapshot.objects.iter().find(|o| o.object_id == target)
        && current.kind != entity_kind(&object.kind)
    {
        out.push(error(
            "invalid_reference_kind",
            format!("target_id is a {}, not a {}", current.kind, object.kind),
            lr,
        ));
    }
    let Some(body) = body else {
        if object.op == "edit" {
            out.push(error("missing_payload", "edit requires changes", lr));
        }
        return out;
    };
    if contains_key(body, "trust") {
        out.push(error(
            "forbidden_trust_claim",
            "trust is server-authored; proposals never set any trust axis",
            lr,
        ));
    }
    for reserved in [
        "promotion_status",
        "structural_completeness",
        "effective_context_hash",
        "effective_assumptions",
        "typed_ast_artifact",
        "typecheck_evidence",
        "verification_tag",
        "certification_status",
        "verification_status",
        "validity",
        "reuse_sites",
    ] {
        if contains_key(body, reserved) {
            out.push(error(
                "forbidden_server_field",
                format!("{reserved} is server-authored; proposals never set it"),
                lr,
            ));
        }
    }
    match body.get("relation").and_then(Value::as_str) {
        Some("same_as") => out.push(error(
            "same_as_forbidden",
            "same_as is not an alignment relation; use expresses / overlaps_with / … and say what does not match",
            lr,
        )),
        Some(relation)
            if object.kind == "alignment"
                && serde_json::from_value::<AlignmentRelation>(Value::from(relation)).is_err() =>
        {
            out.push(error(
                "invalid_relation",
                format!(
                    "relation {relation} is not one of the 11 alignment relations (restriction is written overlaps_with)"
                ),
                lr,
            ))
        }
        _ => {}
    }
    if object.kind == "semantic_entity"
        && object.op == "create"
        && let Some(kind) = body.get("semantic_kind").and_then(Value::as_str)
        && !matches!(
            kind,
            "concept"
                | "declaration"
                | "theory"
                | "problem_schema"
                | "mathematical_object"
                | "proof"
                | "method_pattern"
        )
    {
        out.push(error(
            "kind_not_supported",
            format!("semantic_kind {kind} is not open yet (concept, declaration, theory, problem_schema, mathematical_object, proof, method_pattern)"),
            lr,
        ));
    }
    if matches!(object.kind.as_str(), "alignment" | "representation_binding")
        && let Some(status) = body.get("status").and_then(Value::as_str)
        && !matches!(
            status,
            "unmatched"
                | "retrieved_candidate"
                | "context_checked"
                | "partially_aligned"
                | "ambiguous"
                | "disputed"
                | "incompatible"
        )
    {
        out.push(error(
            "forbidden_alignment_status",
            format!(
                "an Agent cannot set status {status}; reviewed / accepted are explicit user actions"
            ),
            lr,
        ));
    }
    if object.kind == "debt"
        && let Some(status) = body.get("status").and_then(Value::as_str)
        && !matches!(status, "open" | "claimed_paid")
    {
        out.push(error(
            "forbidden_debt_status",
            format!("an Agent writes at most claimed_paid; {status} is set by the user (or the system for obsolete)"),
            lr,
        ));
    }
    if object.kind == "expression_candidate"
        && body.get("candidate_status").and_then(Value::as_str) == Some("typechecked")
    {
        out.push(error(
            "forbidden_candidate_status",
            "candidate_status cannot be set to typechecked by a proposal; only server-side typechecking writes it",
            lr,
        ));
    }
    if object.kind == "evidence"
        && object.op == "create"
        && let Some(kind) = body.get("evidence_kind").and_then(Value::as_str)
        && matches!(kind, "parser_output" | "human_review")
    {
        out.push(error(
            "forbidden_evidence_kind",
            format!(
                "evidence_kind {kind} is system- or user-issued only; proposals cannot create it"
            ),
            lr,
        ));
    }
    if matches!(
        object.kind.as_str(),
        "semantic_entity" | "representation_core"
    ) {
        let baseline = body.get("mathlib_baseline");
        // In changes the baseline is a FieldChange {action, value}.
        let baseline = baseline
            .and_then(|b| b.get("value").filter(|_| b.get("action").is_some()))
            .or(baseline);
        if let Some(baseline) = baseline.filter(|b| b.is_object()) {
            let status = baseline.get("status").and_then(Value::as_str);
            if status != Some("unchecked") || baseline.get("checked").is_some_and(|c| !c.is_null())
            {
                out.push(error(
                    "forbidden_baseline_status",
                    "mathlib_baseline.status must be unchecked; confirmed / not_found are written only by the server's mathlib re-check",
                    lr,
                ));
            }
        }
    }
    if object.op == "edit"
        && let Some(map) = body.as_object()
    {
        let allowed = EDITABLE
            .iter()
            .find(|(kind, _)| *kind == object.kind)
            .map(|(_, keys)| *keys)
            .unwrap_or_default();
        for key in map.keys().filter(|k| !allowed.contains(&k.as_str())) {
            out.push(error(
                "identity_field_edit",
                format!(
                    "{key} cannot be edited on a {}; propose a new object instead",
                    object.kind
                ),
                lr,
            ));
        }
    }
    if !out.is_empty() {
        return out;
    }
    // Typed shape (enums, required fields, field types).
    let mut resolved = body.clone();
    blank_new_refs(&mut resolved);
    let parsed = match (object.kind.as_str(), object.op.as_str()) {
        ("semantic_entity", "create") => {
            serde_json::from_value::<SemanticEntityDraft>(resolved).err()
        }
        ("semantic_entity", _) => serde_json::from_value::<SemanticEntityChanges>(resolved).err(),
        ("alignment", "create") => serde_json::from_value::<AlignmentDraft>(resolved).err(),
        ("alignment", _) => serde_json::from_value::<AlignmentChanges>(resolved).err(),
        ("debt", "create") => serde_json::from_value::<DebtDraft>(resolved).err(),
        ("debt", _) => serde_json::from_value::<DebtChanges>(resolved).err(),
        ("dialect_scope", "create") => serde_json::from_value::<DialectScopeDraft>(resolved).err(),
        ("dialect_scope", _) => serde_json::from_value::<DialectScopeChanges>(resolved).err(),
        ("representation_core", "create") => {
            serde_json::from_value::<RepresentationCoreDraft>(resolved).err()
        }
        ("representation_core", _) => {
            serde_json::from_value::<RepresentationCoreChanges>(resolved).err()
        }
        ("representation_binding", "create") => {
            serde_json::from_value::<RepresentationBindingDraft>(resolved).err()
        }
        ("representation_binding", _) => {
            serde_json::from_value::<RepresentationBindingChanges>(resolved).err()
        }
        ("proof_context", "create") => serde_json::from_value::<ProofContextDraft>(resolved).err(),
        ("proof_state", "create") => serde_json::from_value::<ProofStateDraft>(resolved).err(),
        ("proof_transition", "create") => {
            serde_json::from_value::<ProofTransitionDraft>(resolved).err()
        }
        ("proof_transition", _) => serde_json::from_value::<ProofTransitionChanges>(resolved).err(),
        ("expression_candidate", "create") => {
            serde_json::from_value::<ExpressionCandidateDraft>(resolved).err()
        }
        ("expression_candidate", _) => {
            serde_json::from_value::<ExpressionCandidateChanges>(resolved).err()
        }
        ("evidence", "create") => serde_json::from_value::<EvidenceDraft>(resolved).err(),
        ("evidence", _) => serde_json::from_value::<EvidenceChanges>(resolved).err(),
        ("operational_profile", "create") => {
            serde_json::from_value::<OperationalProfileDraft>(resolved).err()
        }
        ("operational_profile", _) => {
            serde_json::from_value::<OperationalProfileChanges>(resolved).err()
        }
        ("theory_adapter", "create") => {
            serde_json::from_value::<TheoryAdapterDraft>(resolved).err()
        }
        ("theory_adapter", _) => serde_json::from_value::<TheoryAdapterChanges>(resolved).err(),
        ("inference", "create") => serde_json::from_value::<InferenceDraft>(resolved).err(),
        ("inference", _) => serde_json::from_value::<InferenceChanges>(resolved).err(),
        ("transport", "create") => serde_json::from_value::<TransportDraft>(resolved).err(),
        ("transport", _) => serde_json::from_value::<TransportChanges>(resolved).err(),
        ("macro", "create") => serde_json::from_value::<MacroDraft>(resolved).err(),
        ("macro", _) => serde_json::from_value::<MacroChanges>(resolved).err(),
        _ => None,
    };
    if let Some(e) = parsed {
        let msg = e.to_string();
        let code = if msg.contains("same_as") {
            "same_as_forbidden"
        } else if msg.contains("unknown variant") && msg.contains("relation") {
            "invalid_relation"
        } else if msg.contains("unknown variant")
            && matches!(
                object.kind.as_str(),
                "evidence"
                    | "operational_profile"
                    | "theory_adapter"
                    | "inference"
                    | "transport"
                    | "macro"
            )
        {
            "invalid_enum_value"
        } else {
            "invalid_arg"
        };
        let enriched = enrich_payload_error(&object.kind, &object.op, &msg, body);
        out.push(error(code, enriched, lr));
    }
    out
}

const SEMANTIC_ENTITY_NESTED_FIELDS: &[&str] = &[
    "declaration_kind",
    "binders",
    "assumptions",
    "statement",
    "definiens",
    "guards",
    "guard_partition",
    "branches",
    "exclusions",
    "concept",
    "parameters",
    "task",
    "known_instances",
    "canonical_type",
    "defining_declaration",
    "defining_properties",
    "target_declaration",
    "root_state",
    "outline_steps",
    "transition_refs",
    "terminal_state_refs",
    "method_patterns_used",
    "formal_evidence_refs",
    "inference_refs",
    "applicability_guards",
    "input_contract",
    "output_contract",
    "skeleton_steps",
    "instance_refs",
    "trigger_cues",
    "uses_representations",
    "macro_refs",
];

const CONVENTION_KEYS: &[&str] = &[
    "sequence_index_origin",
    "notation",
    "terminology",
    "baseline",
    "other",
];

/// Preserves the exact `"{kind} payload: {msg}"` prefix while appending
/// actionable JSON shape hints for untagged enums, wrapper structs, and common
/// sibling mistakes on the failing object so agents do not burn multiple rounds
/// guessing field names.
fn enrich_payload_error(kind: &str, op: &str, msg: &str, body: &Value) -> String {
    let mut hints: Vec<&'static str> = Vec::new();
    let mut push_hint = |hint: &'static str| {
        if !hints.contains(&hint) {
            hints.push(hint);
        }
    };

    // 1. Direct hints keyed off the serde error message itself.
    if msg.contains("untagged enum SourceContext") {
        push_hint(
            "source_context must be {\"dialect_scope\":\"<id|$new:...>\"}, {\"home_theory\":\"<id|$new:...>\"} (semantic_entity source only), or {\"binding\":\"uncontextualized\",\"reason\":\"...\"}",
        );
    }
    if msg.contains("untagged enum AlignmentSource") {
        push_hint(
            "alignment.source must be \"<id|$new:...>\" or {\"dialect_scope\":\"<id|$new:...>\",\"symbol_id\":\"<symbol_id>\"}",
        );
    }
    if msg.contains("untagged enum ConventionValue") {
        push_hint("conventions[].value must be a JSON bool, integer, or string");
    }
    if msg.contains("struct StructuredText") {
        push_hint(
            "StructuredText must be an object {\"text\":\"...\",\"format\":\"markdown+tex\"} (format optional)",
        );
    }
    if msg.contains("struct GuardPartition")
        || (msg.contains("unknown field") && msg.contains("expected `status` or `note`"))
    {
        push_hint(
            "guard_partition must be {\"status\":\"partition|disjoint_partial|overlapping|unspecified\",\"note\":\"...\"} (note optional)",
        );
    }
    if msg.contains("unknown field") && msg.contains("expected `lang` or `label`") {
        push_hint(
            "preferred_labels[] uses {\"lang\":\"zh\"|\"en\",\"label\":\"...\"} (field is \"label\", not \"text\")",
        );
    }
    if msg.contains("unknown field `binder_type`") {
        push_hint(
            "Binder uses {\"name\":\"...\",\"type\":\"...\",\"role\":\"universal|index|parameter\"}",
        );
    }
    if kind == "debt" && msg.contains("unknown field") && msg.contains("expected `ref` or `note`") {
        push_hint("paid_by[] uses {\"ref\":\"<id|$new:...>\",\"note\":\"...\"} (note optional)");
    }
    if kind == "macro"
        && (msg.contains("struct MacroExpansionRef")
            || (msg.contains("unknown field") && msg.contains("expected `kind` or `id`")))
    {
        push_hint(
            "expansion_refs[] uses {\"kind\":\"proof|proof_transition|inference|transport|evidence\",\"id\":\"<id|$new:...>\"}",
        );
    }
    if msg.contains("struct RequiredAssumption") {
        push_hint(
            "required_assumptions[] uses {\"text\":\"...\",\"debt\":\"<optional id|$new:...>\"}",
        );
    }
    if msg.contains("struct LostInformation") {
        push_hint(
            "lost_information[] uses {\"short\":\"...\",\"claim\":\"...\",\"direction\":\"target_has_source_lacks|source_has_target_lacks|both\"}",
        );
    }
    if op == "edit"
        && (msg.contains("FieldChange")
            || msg.contains("missing field `action`")
            || (msg.contains("unknown variant")
                && msg.contains("`keep`")
                && msg.contains("`set`")
                && msg.contains("`clear`")))
    {
        push_hint(
            "nullable fields in changes use {\"action\":\"set\",\"value\":...} or {\"action\":\"clear\"} (omit to keep)",
        );
    }

    // 2. Sibling structural scan on the failing object so co-occurring schema
    // mistakes are surfaced in the same round instead of one round per field.
    if let Some(map) = body.as_object() {
        if matches!(kind, "semantic_entity" | "representation_core")
            && map
                .get("preferred_labels")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        item.as_object().is_some_and(|obj| {
                            obj.contains_key("text") && !obj.contains_key("label")
                        })
                    })
                })
        {
            push_hint(
                "preferred_labels[] uses {\"lang\":\"zh\"|\"en\",\"label\":\"...\"} (field is \"label\", not \"text\")",
            );
        }

        if kind == "semantic_entity" && op == "create" {
            if map
                .keys()
                .any(|key| SEMANTIC_ENTITY_NESTED_FIELDS.contains(&key.as_str()))
            {
                push_hint(
                    "nest kind-specific fields under semantic_entity.declaration / problem_schema / mathematical_object / proof / method_pattern",
                );
            }
            for container in ["declaration", "problem_schema"] {
                if let Some(sub) = map.get(container).and_then(Value::as_object)
                    && let Some(gp) = sub.get("guard_partition")
                    && !gp.is_null()
                    && !gp
                        .as_object()
                        .is_some_and(|obj| obj.get("status").is_some_and(Value::is_string))
                {
                    push_hint(
                        "guard_partition must be {\"status\":\"partition|disjoint_partial|overlapping|unspecified\",\"note\":\"...\"} (note optional)",
                    );
                }
            }
            if let Some(decl) = map.get("declaration").and_then(Value::as_object) {
                match decl.get("declaration_kind").and_then(Value::as_str) {
                    Some("definition") if decl.get("definiens").is_none_or(Value::is_null) => {
                        push_hint(
                            "declaration_kind \"definition\" requires declaration.definiens (StructuredText: {\"text\":\"...\"})",
                        );
                    }
                    Some("axiom" | "theorem" | "lemma" | "proposition" | "conjecture")
                        if decl.get("statement").is_none_or(Value::is_null) =>
                    {
                        push_hint(
                            "non-definition declaration requires declaration.statement (StructuredText: {\"text\":\"...\"})",
                        );
                    }
                    _ => {}
                }
            }
        }

        if kind == "alignment" {
            if let Some(ctx) = map.get("source_context")
                && (op == "create" || !ctx.is_null())
                && !is_valid_source_context_shape(ctx)
            {
                push_hint(
                    "source_context must be {\"dialect_scope\":\"<id|$new:...>\"}, {\"home_theory\":\"<id|$new:...>\"} (semantic_entity source only), or {\"binding\":\"uncontextualized\",\"reason\":\"...\"}",
                );
            }
            if op == "create"
                && let Some(src) = map.get("source")
                && !is_valid_alignment_source_shape(src)
            {
                push_hint(
                    "alignment.source must be \"<id|$new:...>\" or {\"dialect_scope\":\"<id|$new:...>\",\"symbol_id\":\"<symbol_id>\"}",
                );
            }
        }

        if kind == "dialect_scope"
            && let Some(conventions) = map.get("conventions").and_then(Value::as_array)
        {
            if conventions.iter().any(|c| {
                c.get("key")
                    .and_then(Value::as_str)
                    .is_some_and(|k| !CONVENTION_KEYS.contains(&k))
            }) {
                push_hint(
                    "conventions[].key must be one of sequence_index_origin|notation|terminology|baseline|other",
                );
            }
            if conventions.iter().any(|c| {
                c.get("value")
                    .is_some_and(|v| !(v.is_boolean() || v.is_i64() || v.is_u64() || v.is_string()))
            }) {
                push_hint("conventions[].value must be a JSON bool, integer, or string");
            }
        }

        if kind == "representation_core" {
            let bare_carrier = map.get("carrier").is_some_and(Value::is_string);
            let bare_sig = map
                .get("operations")
                .and_then(Value::as_array)
                .is_some_and(|ops| {
                    ops.iter()
                        .any(|op_entry| op_entry.get("signature").is_some_and(Value::is_string))
                });
            let bare_inv = map
                .get("invariants_and_domain")
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(Value::is_string));
            if bare_carrier || bare_sig || bare_inv {
                push_hint(
                    "StructuredText must be an object {\"text\":\"...\",\"format\":\"markdown+tex\"} (format optional)",
                );
            }
        }
    }

    if hints.is_empty() {
        format!("{kind} payload: {msg}")
    } else {
        format!("{kind} payload: {msg} | hints: {}", hints.join("; "))
    }
}

fn is_valid_source_context_shape(value: &Value) -> bool {
    let Some(map) = value.as_object() else {
        return false;
    };
    let scoped = map.len() == 1 && map.get("dialect_scope").is_some_and(Value::is_string);
    let theory = map.len() == 1 && map.get("home_theory").is_some_and(Value::is_string);
    let uncontextualized = map.len() == 2
        && map.get("binding").and_then(Value::as_str) == Some("uncontextualized")
        && map.get("reason").is_some_and(Value::is_string);
    scoped || theory || uncontextualized
}

fn is_valid_alignment_source_shape(value: &Value) -> bool {
    if value.is_string() {
        return true;
    }
    value.as_object().is_some_and(|map| {
        map.len() == 2
            && map.get("dialect_scope").is_some_and(Value::is_string)
            && map.get("symbol_id").is_some_and(Value::is_string)
    })
}

/// Replace `$new:` references by a syntactically valid placeholder so the
/// typed shape can be checked before ids are allocated.
fn blank_new_refs(value: &mut Value) {
    match value {
        Value::String(s) if s.starts_with("$new:") => *s = "mathscape:pending/ref".into(),
        Value::Array(values) => values.iter_mut().for_each(blank_new_refs),
        Value::Object(map) => map.values_mut().for_each(blank_new_refs),
        _ => {}
    }
}

/// Resolves every `$new:<local_ref>` (and `$new:<local_ref>#<fragment>`) anywhere in a semantic payload.
pub(super) fn resolve_new_refs(
    value: &mut Value,
    ids: &BTreeMap<String, String>,
) -> Result<(), String> {
    match value {
        Value::String(s) if s.starts_with("$new:") => {
            let rest = &s["$new:".len()..];
            let (local, frag) = match rest.split_once('#') {
                Some((l, f)) => (l, Some(f)),
                None => (rest, None),
            };
            let resolved = ids
                .get(local)
                .cloned()
                .ok_or_else(|| format!("$new:{local} does not name an item in this version"))?;
            *s = match frag {
                Some(f) => format!("{resolved}#{f}"),
                None => resolved,
            };
        }
        Value::Array(values) => {
            for v in values {
                resolve_new_refs(v, ids)?;
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                resolve_new_refs(v, ids)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Compiles one semantic item to a planner operation.
pub(super) fn compile(
    object: &ProposedObject,
    object_id: String,
    ids: &BTreeMap<String, String>,
) -> Result<UserChangeOperation, String> {
    let body = |value: &Option<Value>| -> Result<Value, String> {
        let mut value = value.clone().ok_or("missing payload")?;
        resolve_new_refs(&mut value, ids)?;
        Ok(value)
    };
    let expected = || {
        object
            .expected_revision
            .clone()
            .ok_or_else(|| "missing expected_revision".to_owned())
    };
    let parse = |e: serde_json::Error| e.to_string();
    Ok(match (object.kind.as_str(), object.op.as_str()) {
        (_, "retire") => UserChangeOperation::RetireObject {
            object_id,
            expected_revision: expected()?,
        },
        ("semantic_entity", "create") => UserChangeOperation::CreateSemanticEntity {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("semantic_entity", "edit") => UserChangeOperation::EditSemanticEntity {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("alignment", "create") => UserChangeOperation::CreateAlignment {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("alignment", "edit") => UserChangeOperation::EditAlignment {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("debt", "create") => UserChangeOperation::CreateDebt {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("debt", "edit") => UserChangeOperation::EditDebt {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("dialect_scope", "create") => UserChangeOperation::CreateDialectScope {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("dialect_scope", "edit") => UserChangeOperation::EditDialectScope {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("representation_core", "create") => UserChangeOperation::CreateRepresentationCore {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("representation_core", "edit") => UserChangeOperation::EditRepresentationCore {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("representation_binding", "create") => UserChangeOperation::CreateRepresentationBinding {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("representation_binding", "edit") => UserChangeOperation::EditRepresentationBinding {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("proof_context", "create") => UserChangeOperation::CreateProofContext {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("proof_state", "create") => UserChangeOperation::CreateProofState {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("proof_transition", "create") => UserChangeOperation::CreateProofTransition {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("proof_transition", "edit") => UserChangeOperation::EditProofTransition {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("expression_candidate", "create") => UserChangeOperation::CreateExpressionCandidate {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("expression_candidate", "edit") => UserChangeOperation::EditExpressionCandidate {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("evidence", "create") => UserChangeOperation::CreateEvidence {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("evidence", "edit") => UserChangeOperation::EditEvidence {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("operational_profile", "create") => UserChangeOperation::CreateOperationalProfile {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("operational_profile", "edit") => UserChangeOperation::EditOperationalProfile {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("theory_adapter", "create") => UserChangeOperation::CreateTheoryAdapter {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("theory_adapter", "edit") => UserChangeOperation::EditTheoryAdapter {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("inference", "create") => UserChangeOperation::CreateInference {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("inference", "edit") => UserChangeOperation::EditInference {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("transport", "create") => UserChangeOperation::CreateTransport {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("transport", "edit") => UserChangeOperation::EditTransport {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        ("macro", "create") => UserChangeOperation::CreateMacro {
            object_id,
            draft: serde_json::from_value(body(&object.payload)?).map_err(parse)?,
        },
        ("macro", "edit") => UserChangeOperation::EditMacro {
            object_id,
            expected_revision: expected()?,
            changes: serde_json::from_value(body(&object.changes)?).map_err(parse)?,
        },
        (kind, op) => return Err(format!("unsupported {kind} op {op}")),
    })
}

/// Non-blocking review items (S5.2) for this proposal's semantic objects,
/// computed over the head plus the planned changes.
pub(super) fn review_diagnostics(
    snapshot: &MapEditSnapshot,
    changed: &[MapEditObject],
    args: &ProposeArgs,
    ids: &BTreeMap<String, String>,
) -> Vec<Diagnostic> {
    let mut final_map: BTreeMap<String, MapEditObject> = snapshot
        .objects
        .iter()
        .cloned()
        .map(|o| (o.object_id.clone(), o))
        .collect();
    for o in changed {
        final_map.insert(o.object_id.clone(), o.clone());
    }
    let own: BTreeSet<String> = args
        .proposed_objects
        .iter()
        .filter(|o| is_semantic(&o.kind))
        .filter_map(|o| ids.get(&o.local_ref).cloned())
        .collect();
    let target = args.target_object.as_deref().and_then(|t| {
        let bare = t.strip_prefix("$new:").unwrap_or(t);
        ids.get(bare)
            .cloned()
            .or_else(|| t.starts_with("mathscape:").then(|| t.to_owned()))
    });
    mathscape_orchestrator::semantic_plan::review_items(&final_map, &own, target.as_deref())
        .into_iter()
        .map(|item| {
            let mut d = Diagnostic::with_level(
                if item.level == "warn" {
                    Level::Warn
                } else {
                    Level::Info
                },
                item.code,
                item.message,
                super::reverse_lookup(ids, Some(&item.object_id)).as_deref(),
            );
            // Proposal-wide organisational hints (such as multi_target_change_set)
            // are not complaints about an existing workspace object: keep
            // `target_id` only when `local_ref` points at an item of this proposal
            // or the code is specifically about an external object.
            if d.local_ref.is_some() || item.code != "multi_target_change_set" {
                d.target_id = Some(item.object_id);
            }
            d
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn empty_snapshot() -> MapEditSnapshot {
        MapEditSnapshot {
            base_commit: None,
            objects: vec![],
            adopted_by: BTreeMap::new(),
        }
    }

    fn proposed(kind: &str, op: &str, body: Value) -> ProposedObject {
        ProposedObject {
            local_ref: "item".into(),
            kind: kind.into(),
            op: op.into(),
            payload: (op == "create").then_some(body.clone()),
            target_id: (op == "edit").then(|| "mathscape:semantic-entity/1".into()),
            expected_revision: (op == "edit").then(|| "sha256:rev".into()),
            changes: (op == "edit").then_some(body),
            evidence: vec![],
            debts: vec![],
        }
    }

    #[test]
    fn alignment_untagged_source_context_error_includes_all_three_valid_shapes() {
        let obj = proposed(
            "alignment",
            "create",
            json!({
                "source": "mathscape:source-unit/u1",
                "target": "$new:family",
                "relation": "instance_of",
                "source_context": {"uncontextualized": true, "reason": "自含"},
                "evidence_spans": ["mathscape:source-span/s1"],
                "status": "partially_aligned"
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "invalid_arg");
        let msg = &diags[0].message;
        assert!(msg.starts_with("alignment payload:"), "{msg}");
        assert!(msg.contains("{\"dialect_scope\":"), "{msg}");
        assert!(msg.contains("{\"home_theory\":"), "{msg}");
        assert!(msg.contains("\"binding\":\"uncontextualized\""), "{msg}");
    }

    #[test]
    fn alignment_untagged_source_error_mentions_local_symbol_ref_shape() {
        let obj = proposed(
            "alignment",
            "create",
            json!({
                "source": {"unit": "mathscape:source-unit/u1"},
                "target": "$new:family",
                "relation": "instance_of",
                "source_context": {"binding": "uncontextualized", "reason": "自含"},
                "evidence_spans": ["mathscape:source-span/s1"],
                "status": "partially_aligned"
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        let msg = &diags[0].message;
        assert!(msg.contains("symbol_id"), "{msg}");
        assert!(msg.contains("alignment.source"), "{msg}");
    }

    #[test]
    fn semantic_entity_surfaces_cooccurring_sibling_shape_hints_in_one_round() {
        let obj = proposed(
            "semantic_entity",
            "create",
            json!({
                "semantic_kind": "declaration",
                "home_theory": "$new:theory",
                "preferred_labels": [{"lang": "zh", "text": "算子族"}],
                "assumptions": [{"text": "V 为实内积空间"}],
                "declaration": {
                    "declaration_kind": "definition",
                    "guard_partition": "disjoint_partial"
                }
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        let msg = &diags[0].message;
        assert!(msg.starts_with("semantic_entity payload:"), "{msg}");
        assert!(msg.contains("preferred_labels[]"), "{msg}");
        assert!(
            msg.contains("nest kind-specific fields under semantic_entity.declaration"),
            "{msg}"
        );
        assert!(msg.contains("guard_partition must be"), "{msg}");
        assert!(msg.contains("declaration.definiens"), "{msg}");
    }

    #[test]
    fn representation_core_bare_string_structured_text_gets_object_hint() {
        let obj = proposed(
            "representation_core",
            "create",
            json!({
                "home_theory": "$new:theory",
                "preferred_labels": [{"lang": "zh", "label": "几何表示"}],
                "carrier": "x ↦ (P_U x, P_{U⊥} x)",
                "operations": []
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        let msg = &diags[0].message;
        assert!(msg.contains("StructuredText must be an object"), "{msg}");
        assert!(msg.contains("markdown+tex"), "{msg}");
    }

    #[test]
    fn dialect_scope_bad_convention_key_and_non_scalar_value_get_hints() {
        let obj = proposed(
            "dialect_scope",
            "create",
            json!({
                "label": "标准内积",
                "anchor_unit": "mathscape:source-unit/u1",
                "applies_to": "anchor_subtree",
                "conventions": [{
                    "key": "inner_product",
                    "subject": "R^3",
                    "value": {"nested": true},
                    "text": "标准内积"
                }]
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        let msg = &diags[0].message;
        assert!(
            msg.contains("sequence_index_origin|notation|terminology|baseline|other"),
            "{msg}"
        );
        assert!(msg.contains("bool, integer, or string"), "{msg}");
    }

    #[test]
    fn edit_nullable_field_without_field_change_wrapper_gets_action_hint() {
        let obj = proposed(
            "semantic_entity",
            "edit",
            json!({
                "plain_label": "直接传字符串"
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert_eq!(diags.len(), 1);
        let msg = &diags[0].message;
        assert!(msg.contains("{\"action\":\"set\",\"value\":...}"), "{msg}");
        assert!(msg.contains("{\"action\":\"clear\"}"), "{msg}");
    }

    #[test]
    fn valid_uncontextualized_alignment_passes_precheck_cleanly() {
        let obj = proposed(
            "alignment",
            "create",
            json!({
                "source": "mathscape:source-unit/u1",
                "target": "$new:family",
                "relation": "instance_of",
                "source_context": {"binding": "uncontextualized", "reason": "自含"},
                "evidence_spans": ["mathscape:source-span/s1"],
                "status": "partially_aligned"
            }),
        );
        let diags = precheck(&obj, &empty_snapshot());
        assert!(diags.is_empty(), "{diags:?}");
    }
}
