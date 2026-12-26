//! User intent and review contracts. JSON values occur only in read snapshots,
//! never as arbitrary user-supplied replacements.
use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserChangeRequest {
    pub request_id: String,
    pub base_commit: Option<String>,
    pub reason: String,
    pub operations: Vec<UserChangeOperation>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum UserChangeOperation {
    CreateSourceUnit {
        object_id: String,
        draft: SourceUnitDraft,
    },
    CreateSourceRelation {
        object_id: String,
        draft: SourceRelationDraft,
    },
    CreateSourceSpan {
        object_id: String,
        draft: SourceSpanDraft,
    },
    EditSourceUnit {
        object_id: String,
        expected_revision: String,
        changes: SourceUnitChanges,
    },
    EditSourceRelation {
        object_id: String,
        expected_revision: String,
        changes: SourceRelationChanges,
    },
    RetireObject {
        object_id: String,
        expected_revision: String,
    },
    // ---- semantic layer (docs/semantic-write-contract.md S4.2)
    CreateSemanticEntity {
        object_id: String,
        draft: SemanticEntityDraft,
    },
    EditSemanticEntity {
        object_id: String,
        expected_revision: String,
        changes: SemanticEntityChanges,
    },
    CreateAlignment {
        object_id: String,
        draft: AlignmentDraft,
    },
    EditAlignment {
        object_id: String,
        expected_revision: String,
        changes: AlignmentChanges,
    },
    CreateDebt {
        object_id: String,
        draft: DebtDraft,
    },
    EditDebt {
        object_id: String,
        expected_revision: String,
        changes: DebtChanges,
    },
    CreateDialectScope {
        object_id: String,
        draft: DialectScopeDraft,
    },
    EditDialectScope {
        object_id: String,
        expected_revision: String,
        changes: DialectScopeChanges,
    },
    CreateRepresentationCore {
        object_id: String,
        draft: RepresentationCoreDraft,
    },
    EditRepresentationCore {
        object_id: String,
        expected_revision: String,
        changes: RepresentationCoreChanges,
    },
    CreateRepresentationBinding {
        object_id: String,
        draft: RepresentationBindingDraft,
    },
    EditRepresentationBinding {
        object_id: String,
        expected_revision: String,
        changes: RepresentationBindingChanges,
    },
    // ---- proof-local layer (EMIR E2; ProofContext and ProofState are immutable)
    CreateProofContext {
        object_id: String,
        draft: ProofContextDraft,
    },
    CreateProofState {
        object_id: String,
        draft: ProofStateDraft,
    },
    CreateProofTransition {
        object_id: String,
        draft: ProofTransitionDraft,
    },
    EditProofTransition {
        object_id: String,
        expected_revision: String,
        changes: ProofTransitionChanges,
    },
    CreateExpressionCandidate {
        object_id: String,
        draft: ExpressionCandidateDraft,
    },
    EditExpressionCandidate {
        object_id: String,
        expected_revision: String,
        changes: ExpressionCandidateChanges,
    },
    // ---- evidence, operational profiles & theory adapters (EMIR E3)
    CreateEvidence {
        object_id: String,
        draft: EvidenceDraft,
    },
    EditEvidence {
        object_id: String,
        expected_revision: String,
        changes: EvidenceChanges,
    },
    CreateOperationalProfile {
        object_id: String,
        draft: OperationalProfileDraft,
    },
    EditOperationalProfile {
        object_id: String,
        expected_revision: String,
        changes: OperationalProfileChanges,
    },
    CreateTheoryAdapter {
        object_id: String,
        draft: TheoryAdapterDraft,
    },
    EditTheoryAdapter {
        object_id: String,
        expected_revision: String,
        changes: TheoryAdapterChanges,
    },
    // ---- R/D/T/X deduction layer (EMIR E4)
    CreateInference {
        object_id: String,
        draft: InferenceDraft,
    },
    EditInference {
        object_id: String,
        expected_revision: String,
        changes: InferenceChanges,
    },
    CreateTransport {
        object_id: String,
        draft: TransportDraft,
    },
    EditTransport {
        object_id: String,
        expected_revision: String,
        changes: TransportChanges,
    },
    CreateMacro {
        object_id: String,
        draft: MacroDraft,
    },
    EditMacro {
        object_id: String,
        expected_revision: String,
        changes: MacroChanges,
    },
    /// User-only: explicit alignment review on the review page. Never the
    /// side effect of accepting a proposal; no proposal compiles to it.
    SetAlignmentReview {
        object_id: String,
        expected_revision: String,
        status: AlignmentReviewStatus,
        #[serde(default)]
        note: Option<String>,
    },
    /// User-only: explicit representation binding review in the Inspector.
    SetRepresentationBindingReview {
        object_id: String,
        expected_revision: String,
        status: AlignmentReviewStatus,
        #[serde(default)]
        note: Option<String>,
    },
    /// User-only: confirm, waive or re-open a map debt.
    SetDebtSettlement {
        object_id: String,
        expected_revision: String,
        settlement: DebtSettlement,
        #[serde(default)]
        note: Option<String>,
    },
    /// Server-only: result of a mathlib baseline lookup in the local
    /// profile. Desktop mutation commands refuse it from the UI.
    RecordMathlibBaseline {
        object_id: String,
        expected_revision: String,
        outcome: BaselineCheckOutcome,
    },
}
impl UserChangeOperation {
    pub fn object_id(&self) -> &str {
        match self {
            Self::CreateSourceUnit { object_id, .. }
            | Self::CreateSourceRelation { object_id, .. }
            | Self::CreateSourceSpan { object_id, .. }
            | Self::EditSourceUnit { object_id, .. }
            | Self::EditSourceRelation { object_id, .. }
            | Self::RetireObject { object_id, .. }
            | Self::CreateSemanticEntity { object_id, .. }
            | Self::EditSemanticEntity { object_id, .. }
            | Self::CreateAlignment { object_id, .. }
            | Self::EditAlignment { object_id, .. }
            | Self::CreateDebt { object_id, .. }
            | Self::EditDebt { object_id, .. }
            | Self::CreateDialectScope { object_id, .. }
            | Self::EditDialectScope { object_id, .. }
            | Self::CreateRepresentationCore { object_id, .. }
            | Self::EditRepresentationCore { object_id, .. }
            | Self::CreateRepresentationBinding { object_id, .. }
            | Self::EditRepresentationBinding { object_id, .. }
            | Self::CreateProofContext { object_id, .. }
            | Self::CreateProofState { object_id, .. }
            | Self::CreateProofTransition { object_id, .. }
            | Self::EditProofTransition { object_id, .. }
            | Self::CreateExpressionCandidate { object_id, .. }
            | Self::EditExpressionCandidate { object_id, .. }
            | Self::CreateEvidence { object_id, .. }
            | Self::EditEvidence { object_id, .. }
            | Self::CreateOperationalProfile { object_id, .. }
            | Self::EditOperationalProfile { object_id, .. }
            | Self::CreateTheoryAdapter { object_id, .. }
            | Self::EditTheoryAdapter { object_id, .. }
            | Self::CreateInference { object_id, .. }
            | Self::EditInference { object_id, .. }
            | Self::CreateTransport { object_id, .. }
            | Self::EditTransport { object_id, .. }
            | Self::CreateMacro { object_id, .. }
            | Self::EditMacro { object_id, .. }
            | Self::SetAlignmentReview { object_id, .. }
            | Self::SetRepresentationBindingReview { object_id, .. }
            | Self::SetDebtSettlement { object_id, .. }
            | Self::RecordMathlibBaseline { object_id, .. } => object_id,
        }
    }
    /// Operations only an explicit user action on the review page may
    /// produce. An Agent proposal never compiles to them.
    pub fn is_user_only(&self) -> bool {
        matches!(
            self,
            Self::SetAlignmentReview { .. }
                | Self::SetRepresentationBindingReview { .. }
                | Self::SetDebtSettlement { .. }
        )
    }
    /// Operations only the server itself authors.
    pub fn is_server_only(&self) -> bool {
        matches!(self, Self::RecordMathlibBaseline { .. })
    }
    /// Object id created by this operation, if it creates one.
    pub fn created_object_id(&self) -> Option<&str> {
        match self {
            Self::CreateSourceUnit { object_id, .. }
            | Self::CreateSourceRelation { object_id, .. }
            | Self::CreateSourceSpan { object_id, .. }
            | Self::CreateSemanticEntity { object_id, .. }
            | Self::CreateAlignment { object_id, .. }
            | Self::CreateDebt { object_id, .. }
            | Self::CreateDialectScope { object_id, .. }
            | Self::CreateRepresentationCore { object_id, .. }
            | Self::CreateRepresentationBinding { object_id, .. }
            | Self::CreateProofContext { object_id, .. }
            | Self::CreateProofState { object_id, .. }
            | Self::CreateProofTransition { object_id, .. }
            | Self::CreateExpressionCandidate { object_id, .. }
            | Self::CreateEvidence { object_id, .. }
            | Self::CreateOperationalProfile { object_id, .. }
            | Self::CreateTheoryAdapter { object_id, .. }
            | Self::CreateInference { object_id, .. }
            | Self::CreateTransport { object_id, .. }
            | Self::CreateMacro { object_id, .. } => Some(object_id),
            _ => None,
        }
    }
    pub fn expected_revision(&self) -> Option<&str> {
        match self {
            Self::EditSourceUnit {
                expected_revision, ..
            }
            | Self::EditSourceRelation {
                expected_revision, ..
            }
            | Self::RetireObject {
                expected_revision, ..
            }
            | Self::EditSemanticEntity {
                expected_revision, ..
            }
            | Self::EditAlignment {
                expected_revision, ..
            }
            | Self::EditDebt {
                expected_revision, ..
            }
            | Self::EditDialectScope {
                expected_revision, ..
            }
            | Self::EditRepresentationCore {
                expected_revision, ..
            }
            | Self::EditRepresentationBinding {
                expected_revision, ..
            }
            | Self::EditProofTransition {
                expected_revision, ..
            }
            | Self::EditExpressionCandidate {
                expected_revision, ..
            }
            | Self::EditEvidence {
                expected_revision, ..
            }
            | Self::EditOperationalProfile {
                expected_revision, ..
            }
            | Self::EditTheoryAdapter {
                expected_revision, ..
            }
            | Self::EditInference {
                expected_revision, ..
            }
            | Self::EditTransport {
                expected_revision, ..
            }
            | Self::EditMacro {
                expected_revision, ..
            }
            | Self::SetAlignmentReview {
                expected_revision, ..
            }
            | Self::SetRepresentationBindingReview {
                expected_revision, ..
            }
            | Self::SetDebtSettlement {
                expected_revision, ..
            }
            | Self::RecordMathlibBaseline {
                expected_revision, ..
            } => Some(expected_revision),
            _ => None,
        }
    }
}

/// Fully materialized, server-authored source evidence used by the proposal
/// planner. Agents never send this structure directly: `propose_changes`
/// validates a locator and fills the fields before creating the operation.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceSpanDraft {
    pub granularity: SpanGranularity,
    pub layout: LayoutKind,
    pub page: Option<PageCoordinate>,
    pub bounding_boxes: Vec<BoundingBox>,
    pub marker_block_ids: Vec<String>,
    pub markdown: Option<MarkdownLocator>,
    pub exact_text_artifact: Option<StableId>,
    pub normalized_text_hash: Option<ContentHash>,
}

// Explicit tagged changes avoid serde's missing/null ambiguity for Option<Option<T>>.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(
    tag = "action",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FieldChange<T> {
    #[default]
    Keep,
    Set(T),
    Clear,
}
impl<T> FieldChange<T> {
    pub fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }
    /// Applies the change to a nullable field.
    pub fn apply_to(&self, field: &mut Option<T>)
    where
        T: Clone,
    {
        match self {
            Self::Keep => {}
            Self::Set(value) => *field = Some(value.clone()),
            Self::Clear => *field = None,
        }
    }
}

/// Addressable source-local citation embedded in `SourceSemanticUnit` (E3.1a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalReferenceDraft {
    pub ref_id: String,
    pub surface_form: String,
    pub source_span: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_local_label: Option<String>,
    #[serde(default)]
    pub candidate_targets: Vec<String>,
    pub status: LocalReferenceStatus,
    pub resolution_reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub origins: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceUnitDraft {
    pub kind: DiscoveryUnitKind,
    pub display_title: Option<String>,
    pub parent: Option<String>,
    pub source_spans: Vec<String>,
    pub completeness: UnitCompleteness,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_references: Vec<LocalReferenceDraft>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SourceUnitChanges {
    #[serde(default)]
    pub display_title: FieldChange<String>,
    #[serde(default)]
    pub parent: FieldChange<String>,
    pub completeness: Option<UnitCompleteness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_references: Option<Vec<LocalReferenceDraft>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceRelationDraft {
    pub relation: DiscoveryRelationKind,
    pub source: String,
    pub target: String,
    pub evidence_spans: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SourceRelationChanges {
    pub relation: Option<DiscoveryRelationKind>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub evidence_spans: Option<Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImpactPlanStatus {
    Ready,
    Blocked,
    Conflicted,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ImpactDiagnostic {
    pub code: String,
    pub object_id: Option<String>,
    pub message: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ImpactItem {
    pub object_id: String,
    pub kind: String,
    pub action: String,
    pub reason: String,
    pub current_revision: Option<String>,
    pub proposed_revision: Option<String>,
    #[serde(default)]
    pub display_title: Option<String>,
    #[serde(default)]
    pub reason_codes: Vec<String>,
    #[serde(default)]
    pub related_objects: Vec<ImpactObjectRef>,
    #[serde(default)]
    pub protected_by_decisions: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ImpactObjectRef {
    pub object_id: String,
    pub revision_id: String,
    pub kind: String,
    pub display_title: Option<String>,
    pub reference_kind: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ImpactPlan {
    pub version: String,
    pub request_id: String,
    pub base_commit: Option<String>,
    pub plan_fingerprint: String,
    pub status: ImpactPlanStatus,
    pub direct_changes: Vec<ImpactItem>,
    pub affected_objects: Vec<ImpactItem>,
    pub diagnostics: Vec<ImpactDiagnostic>,
    /// Problems that already exist in the head on objects the request does
    /// not touch. Only the staged-proposal planner fills this; they do not
    /// block and are shown as "workspace object problems".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub head_issues: Vec<ImpactDiagnostic>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct ObjectRevisionReceipt {
    pub object_id: String,
    pub kind: String,
    pub previous_revision: Option<String>,
    pub current_revision: String,
    pub lifecycle: String,
    pub action: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct CommitReceipt {
    pub version: String,
    pub request_id: String,
    pub plan_fingerprint: String,
    pub base_commit: Option<String>,
    pub commit_id: String,
    pub committed_at: String,
    pub objects: Vec<ObjectRevisionReceipt>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct EditOption {
    pub object_id: String,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct EditableField {
    pub name: String,
    pub field_type: String,
    pub value: Value,
    pub constraints: Vec<String>,
}
/// Compact provenance pointing an accepted map object or staged proposal back
/// to the participatory working claim (`WorkingClaim`) it was compiled from (C2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OriginDraftProvenance {
    pub claim_id: String,
    pub inquiry_id: String,
    pub user_claim: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_mirror: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_snapshot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_label: Option<String>,
}

/// Asynchronous agent review state attached to an accepted map object after a
/// substantive user amendment in R4 (C2 / V7: participatory-subgraph-v0.1.md §4.5).
/// Never mutates `map_objects` payloads and never raises `Trust`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentReviewState {
    /// `"pending_agent_review"` | `"agent_confirmed"` | `"counterexample_warning"`
    pub status: String,
    pub object_revision: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amended_fields: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterexample_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_change_set_id: Option<String>,
    #[serde(default)]
    pub user_acknowledged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledged_at: Option<String>,
    pub updated_at: String,
}

/// Acceptance / ownership provenance of an accepted map object (R4 / §6.3, C2).
/// Records *who* confirmed or amended the object; never raises `Trust`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ObjectOwnership {
    /// `"accepted_as_proposed"` | `"accepted_with_amendment"` | `"batch_accepted"`
    pub decision_mode: String,
    pub change_set_id: String,
    pub version: i64,
    pub decided_by: String,
    pub decided_at: String,
    /// Fields amended by the user before acceptance (non-empty for `"accepted_with_amendment"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amended_fields: Vec<String>,
    /// Original participatory working claim (`origin_draft_id`) when compiled from C1/C2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_draft: Option<OriginDraftProvenance>,
    /// Asynchronous review / counterexample warning state after substantive user edits (V7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_review: Option<AgentReviewState>,
}

/// Purely surface/editorial display fields whose direct edit in R4 does NOT
/// require asynchronous agent mathematical re-verification (C2 / V7:
/// `docs/proposals/participatory-subgraph-v0.1.md` §4.5).
///
/// Everything outside this conservative list — mathematical statements, guards,
/// preconditions, exclusions, relations, symbol/assumption maps, transport maps,
/// proof steps, debts, conventions, kinds, and evidence summaries — is
/// substantive.
pub fn is_editorial_only_amendment_field(kind: &str, field: &str) -> bool {
    let normalized = if kind == "semantic_entity"
        && let Some((prefix, rest)) = field.split_once('.')
        && matches!(
            prefix,
            "declaration" | "problem_schema" | "mathematical_object" | "proof" | "method_pattern"
        ) {
        rest
    } else {
        field
    };
    matches!(
        normalized,
        "plain_label"
            | "plain_note"
            | "description"
            | "aliases"
            | "preferred_labels"
            | "map_label"
            | "label"
            | "display_title"
            | "home_theory"
            | "cost_notes"
            | "value_notes"
            | "payoff_hint"
            | "failure_note"
            | "trigger_cues"
    )
}

/// Returns `true` when editing `field` on an object of `kind` modifies
/// mathematical substance and should trigger async agent review upon acceptance (C2 / V7).
pub fn is_substantive_amendment_field(kind: &str, field: &str) -> bool {
    !is_editorial_only_amendment_field(kind, field)
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct EditContext {
    pub version: String,
    pub base_commit: Option<String>,
    pub object_id: String,
    pub current_revision: String,
    pub lifecycle: String,
    pub kind: String,
    pub editable_fields: Vec<EditableField>,
    pub available_parents: Vec<EditOption>,
    pub related_relations: Vec<EditOption>,
    pub evidence_spans: Vec<EditOption>,
    pub can_retire: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ownership: Option<ObjectOwnership>,
}

/// Backend-only snapshot shared by storage and the pure planner.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MapEditObject {
    pub object_id: String,
    pub revision: String,
    pub kind: String,
    pub lifecycle: String,
    pub payload: Value,
    pub endpoints: Vec<RelationEndpoint>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MapEditSnapshot {
    pub base_commit: Option<String>,
    pub objects: Vec<MapEditObject>,
    #[serde(default)]
    pub adopted_by: std::collections::BTreeMap<String, Vec<String>>,
}

/// Internal materialized payload, validated by the planner and transaction
/// invariants. This type is never accepted by a Desktop mutation command.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct MapEditPayload(pub Value);
impl MapEditPayload {
    /// Resolves `payload_kind` without silently falling back to an unrelated kind.
    pub fn try_entity_kind(&self) -> Option<EntityKind> {
        match self.0["payload_kind"].as_str()? {
            "unit_relation" => Some(EntityKind::SourceUnitRelation),
            "span" => Some(EntityKind::SourceSpan),
            "semantic_unit" => Some(EntityKind::SourceSemanticUnit),
            kind => SemanticPayload::entity_kind_of(kind),
        }
    }
}
impl EntityPayload for MapEditPayload {
    fn entity_kind(&self) -> EntityKind {
        self.try_entity_kind().unwrap_or_else(|| {
            panic!(
                "validated MapEditPayload must carry a known payload_kind, got {:?}",
                self.0["payload_kind"]
            )
        })
    }
    fn payload_shape(&self) -> PayloadShape {
        if self.entity_kind() == EntityKind::SourceUnitRelation {
            PayloadShape::Relation
        } else {
            PayloadShape::Entity
        }
    }
}
