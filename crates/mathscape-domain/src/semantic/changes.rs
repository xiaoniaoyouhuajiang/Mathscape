//! Edit whitelists of semantic objects (contract S4.3). An absent field
//! keeps its value. Identity fields are not representable here: changing
//! them means proposing a new object.
use super::*;
use crate::FieldChange;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SemanticEntityChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_labels: Option<Vec<PreferredLabel>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_label: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_theory: Option<String>,
    /// Same keys, subjects and values as before, in the same order; only
    /// the wording (`text`, `basis`, …) may change or new entries be added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conventions: Option<Vec<Convention>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub mathlib_baseline: FieldChange<MathlibBaseline>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub description: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses_entities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<Vec<ExclusionSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_steps: Option<Vec<OutlineStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_state_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_patterns_used: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formal_evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inference_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton_steps: Option<Vec<OutlineStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_cues: Option<Vec<StructuredText>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses_representations: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_refs: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AlignmentChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<AlignmentRelation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_context: Option<SourceContext>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub target_context: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_branches: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_guards: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub theory_adapter: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter_map: Option<Vec<ParameterMapEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term_index_map: Option<Vec<TermIndexMapEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_assumptions: Option<Vec<RequiredAssumption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_information: Option<Vec<LostInformation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_spans: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AlignmentReviewStatus>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub map_label: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebtChanges {
    /// Only `open` ↔ `claimed_paid` through an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<DebtStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_by: Option<Vec<PaidByRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obligation: Option<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub failure_note: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub payoff_hint: FieldChange<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialectScopeChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conventions: Option<Vec<Convention>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_symbols: Option<Vec<LocalSymbolEntry>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepresentationCoreChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_theory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_labels: Option<Vec<PreferredLabel>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_label: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub represented_object: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operations: Option<Vec<RepresentationOperation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invariants_and_domain: Option<Vec<StructuredText>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conventions: Option<Vec<Convention>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub mathlib_baseline: FieldChange<MathlibBaseline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses_entities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub default_profile: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub description: FieldChange<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepresentationBindingChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_map: Option<Vec<SymbolBindingEntry>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub theory_adapter: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub operational_profile: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_and_domain_adaptations: Option<Vec<StructuredText>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_information: Option<Vec<LostInformation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_spans: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AlignmentReviewStatus>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub map_label: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`ProofTransition`]. `transition_kind`,
/// `input_states`, and `output_states` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProofTransitionChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_assumptions: Option<Vec<LocalAssumptionRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instantiations: Option<Vec<InstantiationEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_entities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discharges_assumptions: Option<Vec<LocalAssumptionRef>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub source_unit: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub transport_ref: FieldChange<TransportStepRef>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`ExpressionCandidate`]. `dialect_scope`,
/// `proof_context`, and `surface_latex` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExpressionCandidateChanges {
    /// Only `parsed | disambiguated | rejected` through an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_status: Option<ExpressionCandidateStatus>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub parsed_ast_artifact: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_spans: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`EvidenceRecord`]. `evidence_kind`, `receipt_refs`,
/// `source_spans`, `refutation_scope`, `broken_guards`, and `witness_summary`
/// are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceChanges {
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub summary: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caveats: Option<Vec<String>>,
}

/// Editable whitelist of [`OperationalProfile`]. `representation_core` and
/// `granularity` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationalProfileChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub audience_kind: FieldChange<ProfileAudienceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_operators: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub cost_notes: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub task_context: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub description: FieldChange<String>,
}

/// Editable whitelist of [`TheoryAdapter`]. `source`, `target_theory`, and
/// `directionality` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TheoryAdapterChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_map: Option<Vec<AdapterSymbolMapEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumption_map: Option<Vec<AdapterAssumptionMapEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_guards: Option<Vec<GuardSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse_guards: Option<Vec<GuardSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserved_properties: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_information: Option<Vec<LostInformation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exceptions: Option<Vec<AdapterException>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`InferenceRecord`]. `representation`, `conclusion`,
/// `premises`, and `aggregation` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InferenceChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<InferenceLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_label: Option<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub macro_ref: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub witness_transition: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expands_to: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`TransportRecord`]. `source_representation`,
/// `target_representation`, and `transport_tier` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransportChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward_map: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub reverse_map: FieldChange<StructuredText>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub source_schema: FieldChange<StructuredText>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub target_schema: FieldChange<StructuredText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preconditions: Option<Vec<GuardSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserved_invariants: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_information: Option<Vec<LostInformation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<Vec<ExclusionSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild_evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse_evidence_refs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness_transitions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub plain_note: FieldChange<String>,
}

/// Editable whitelist of [`MacroRecord`]. `extension_kind`, `parameters`, and
/// `contract` are identity fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MacroChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub declaration: FieldChange<String>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub method_pattern: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expansion_refs: Option<Vec<MacroExpansionRef>>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub trust_boundary_note: FieldChange<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_cues: Option<Vec<StructuredText>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<MacroScope>,
    #[serde(default, skip_serializing_if = "FieldChange::is_keep")]
    pub value_notes: FieldChange<MacroValueNotes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_refs: Option<Vec<String>>,
}

/// Result of one server-side mathlib lookup (decision S13-8). Only the
/// baseline re-check entry point builds this; no proposal compiles to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BaselineCheckOutcome {
    /// `confirmed` or `not_found`; `unchecked` is rejected.
    pub status: BaselineStatus,
    pub check: BaselineCheck,
}

/// Debt settlement a user sets explicitly on the review page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DebtSettlement {
    /// Confirm a `claimed_paid` debt as paid.
    Paid,
    /// Waive an open or claimed debt (a reason is required).
    Waived,
    /// Re-open a claimed, paid or waived debt.
    Open,
}
