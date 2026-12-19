//! Semantic layer of the map (EMIR v0.2, first slice): shared objects
//! (`SemanticEntity`), alignments, map debts and a minimal dialect scope.
//!
//! Contract: `docs/semantic-write-contract.md`. These payloads are stored in
//! the same `{payload_kind, payload}` envelope as [`SourcePayload`]; the
//! `payload_kind` values never overlap, so [`DomainPayload`] can wrap both
//! without changing the shape of rows already in a workspace.
//!
//! Drafts (`*Draft`) are what an Agent or a user may propose. Fields that
//! only the server may author (trust, derived alignment axis, confirmed
//! mathlib baselines, user-only statuses) are absent from drafts and are
//! filled by the planner.
use crate::{
    ActorRef, AlignmentStatus, Confidence, CurationStatus, EntityKind, EntityPayload, ParseStatus,
    PayloadShape, ProofStatus, ProvenanceStatus, SegmentationStatus, SourcePayload, TrustRecord,
    TypingStatus,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod changes;
mod display;
pub use changes::*;
pub use display::*;

/// Schema version written in the header of every semantic map object.
pub const SEMANTIC_SCHEMA_VERSION: &str = "mathscape-semantic-1";

/// 唯一能写 `RecordMathlibBaseline` 的作者：服务端在本地 profile 的 mathlib
/// 源码里核对名称后写入。
pub const MATHLIB_BASELINE_ACTOR: &str = "system:mathlib-baseline";

/// Stable id prefixes of server-generated semantic objects (contract S3 & S14).
pub const SEMANTIC_ENTITY_ID_KIND: &str = "semantic-entity";
pub const ALIGNMENT_ID_KIND: &str = "alignment";
pub const DEBT_ID_KIND: &str = "debt";
pub const DIALECT_SCOPE_ID_KIND: &str = "dialect-scope";
pub const REPRESENTATION_CORE_ID_KIND: &str = "representation-core";
pub const REPRESENTATION_BINDING_ID_KIND: &str = "representation-binding";
pub const PROOF_CONTEXT_ID_KIND: &str = "proof-context";
pub const PROOF_STATE_ID_KIND: &str = "proof-state";
pub const PROOF_TRANSITION_ID_KIND: &str = "proof-transition";
pub const EXPRESSION_CANDIDATE_ID_KIND: &str = "expression-candidate";
pub const EVIDENCE_ID_KIND: &str = "evidence";
pub const OPERATIONAL_PROFILE_ID_KIND: &str = "operational-profile";
pub const THEORY_ADAPTER_ID_KIND: &str = "theory-adapter";
pub const INFERENCE_ID_KIND: &str = "inference";
pub const TRANSPORT_ID_KIND: &str = "transport";
pub const MACRO_ID_KIND: &str = "macro";

/// Either layer's payload. Untagged: both inner enums carry their own
/// `payload_kind` and their value spaces are disjoint.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum DomainPayload {
    Source(SourcePayload),
    Semantic(SemanticPayload),
}

impl EntityPayload for DomainPayload {
    fn entity_kind(&self) -> EntityKind {
        match self {
            Self::Source(payload) => payload.entity_kind(),
            Self::Semantic(payload) => payload.entity_kind(),
        }
    }

    fn payload_shape(&self) -> PayloadShape {
        match self {
            Self::Source(payload) => payload.payload_shape(),
            Self::Semantic(payload) => payload.payload_shape(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "payload_kind", content = "payload", rename_all = "snake_case")]
pub enum SemanticPayload {
    SemanticEntity(SemanticEntity),
    Alignment(Alignment),
    Debt(DebtRecord),
    DialectScope(DialectScope),
    RepresentationCore(RepresentationCore),
    RepresentationBinding(RepresentationBinding),
    ProofContext(ProofContext),
    ProofState(ProofState),
    ProofTransition(ProofTransition),
    ExpressionCandidate(ExpressionCandidate),
    Evidence(EvidenceRecord),
    OperationalProfile(OperationalProfile),
    TheoryAdapter(TheoryAdapter),
    Inference(InferenceRecord),
    Transport(TransportRecord),
    Macro(MacroRecord),
}

impl SemanticPayload {
    /// The `payload_kind` → entity kind table shared with untyped readers.
    pub fn entity_kind_of(payload_kind: &str) -> Option<EntityKind> {
        Some(match payload_kind {
            "semantic_entity" => EntityKind::SemanticEntity,
            "alignment" => EntityKind::Alignment,
            "debt" => EntityKind::Debt,
            "dialect_scope" => EntityKind::DialectScope,
            "representation_core" => EntityKind::RepresentationCore,
            "representation_binding" => EntityKind::RepresentationBinding,
            "proof_context" => EntityKind::ProofContext,
            "proof_state" => EntityKind::ProofState,
            "proof_transition" => EntityKind::ProofTransition,
            "expression_candidate" => EntityKind::ExpressionCandidate,
            "evidence" => EntityKind::Evidence,
            "operational_profile" => EntityKind::OperationalProfile,
            "theory_adapter" => EntityKind::TheoryAdapter,
            "inference" => EntityKind::Inference,
            "transport" => EntityKind::Transport,
            "macro" => EntityKind::Macro,
            _ => return None,
        })
    }
}

impl EntityPayload for SemanticPayload {
    fn entity_kind(&self) -> EntityKind {
        match self {
            Self::SemanticEntity(_) => EntityKind::SemanticEntity,
            Self::Alignment(_) => EntityKind::Alignment,
            Self::Debt(_) => EntityKind::Debt,
            Self::DialectScope(_) => EntityKind::DialectScope,
            Self::RepresentationCore(_) => EntityKind::RepresentationCore,
            Self::RepresentationBinding(_) => EntityKind::RepresentationBinding,
            Self::ProofContext(_) => EntityKind::ProofContext,
            Self::ProofState(_) => EntityKind::ProofState,
            Self::ProofTransition(_) => EntityKind::ProofTransition,
            Self::ExpressionCandidate(_) => EntityKind::ExpressionCandidate,
            Self::Evidence(_) => EntityKind::Evidence,
            Self::OperationalProfile(_) => EntityKind::OperationalProfile,
            Self::TheoryAdapter(_) => EntityKind::TheoryAdapter,
            Self::Inference(_) => EntityKind::Inference,
            Self::Transport(_) => EntityKind::Transport,
            Self::Macro(_) => EntityKind::Macro,
        }
    }
    // Alignments and representation bindings are revisable entities that the
    // map draws as edges (contract S2.4, S14.4), so every semantic payload has
    // the entity shape.
}

// ---------------------------------------------------------------- shared

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreferredLabel {
    pub lang: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConventionKey {
    SequenceIndexOrigin,
    Notation,
    Terminology,
    Baseline,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Explicitness {
    Explicit,
    Inherited,
    Conventional,
    Inferred,
}

/// Scalar value of a convention (`0`, `1`, `"mathlib"`, `true`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ConventionValue {
    Bool(bool),
    Integer(i64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Convention {
    pub key: ConventionKey,
    pub subject: String,
    pub value: ConventionValue,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicitness: Option<Explicitness>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

/// Structured text (no expression AST, contract S2.3). `evidence_spans`
/// are wording evidence, never ownership.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructuredText {
    pub text: String,
    #[serde(default = "markdown_tex")]
    pub format: String,
    #[serde(default)]
    pub evidence_spans: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn markdown_tex() -> String {
    "markdown+tex".into()
}

// ---------------------------------------------------------- SemanticEntity

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SemanticKind {
    Concept,
    Declaration,
    Theory,
    ProblemSchema,
    MathematicalObject,
    Proof,
    MethodPattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationKind {
    Definition,
    Axiom,
    Theorem,
    Lemma,
    Proposition,
    Conjecture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BinderRole {
    Universal,
    Index,
    Parameter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Binder {
    pub name: String,
    #[serde(rename = "type")]
    pub binder_type: String,
    pub role: BinderRole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GuardPartitionStatus {
    Partition,
    DisjointPartial,
    Overlapping,
    Unspecified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuardPartition {
    pub status: GuardPartitionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuardSpec {
    pub guard_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub predicate: StructuredText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarationBranch {
    pub branch_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guards: Vec<String>,
    #[serde(default)]
    pub is_degenerate: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binders: Vec<Binder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<StructuredText>,
    pub conclusion: StructuredText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProblemBranch {
    pub branch_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guards: Vec<String>,
    #[serde(default)]
    pub is_degenerate: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<StructuredText>,
    pub task: StructuredText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionKind {
    Undefined,
    Diverges,
    OutOfScope,
    Counterexample,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExclusionSpec {
    pub case: StructuredText,
    pub kind: ExclusionKind,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
    /// Optional structured `Evidence` records supporting this exclusion (E3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarationBody {
    pub declaration_kind: DeclarationKind,
    #[serde(default)]
    pub binders: Vec<Binder>,
    #[serde(default)]
    pub assumptions: Vec<StructuredText>,
    #[serde(default)]
    pub statement: Option<StructuredText>,
    #[serde(default)]
    pub definiens: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guards: Vec<GuardSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_partition: Option<GuardPartition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<DeclarationBranch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<ExclusionSpec>,
    #[serde(default)]
    pub uses_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProblemSchemaBody {
    pub parameters: Vec<Binder>,
    #[serde(default)]
    pub assumptions: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guards: Vec<GuardSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_partition: Option<GuardPartition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<ProblemBranch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<ExclusionSpec>,
    #[serde(default)]
    pub known_instances: Vec<Value>,
    #[serde(default)]
    pub uses_entities: Vec<String>,
}

/// mathlib reference baseline (contract S2.2, decision S13-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BaselineStatus {
    /// Written by an Agent or user; nobody has looked the name up yet.
    Unchecked,
    /// The server found the name in the local profile's mathlib.
    Confirmed,
    /// The server looked in the local profile's mathlib and did not find it.
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BaselineCheckMethod {
    MathlibSource,
    Loogle,
}

/// Server-authored record of one baseline lookup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BaselineCheck {
    pub mathlib_version: String,
    pub profile_id: String,
    pub method: BaselineCheckMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MathlibBaseline {
    pub decl: Option<String>,
    #[serde(default)]
    pub module: Option<String>,
    #[serde(default)]
    pub relation_hint: Option<AlignmentRelation>,
    #[serde(default)]
    pub note: Option<String>,
    pub status: BaselineStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<BaselineCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineStep {
    pub step_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub summary: StructuredText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

/// Shared mathematical individual (EMIR §7.1, E1.1), distinct from both a
/// broad `concept` family and a formal `declaration`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MathematicalObjectBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Binder>,
    pub canonical_type: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defining_declaration: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defining_properties: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<ExclusionSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_entities: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofStrategyKind {
    Direct,
    Induction,
    Contradiction,
    CaseSplit,
    GeneratingFunction,
    Transport,
    Constructive,
    Other,
}

/// Shared proof route (EMIR §7.1/§7.3, E1.2 + E2 + E3), distinct from a
/// book-local `source_unit(kind = "proof")`. `structural_completeness` is
/// server-authored on [`SemanticEntity`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProofBody {
    pub target_declaration: String,
    pub proof_strategy_kind: ProofStrategyKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_assumptions: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline_steps: Vec<OutlineStep>,
    /// Optional entry `ProofState` (identity field; immutable after creation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_state: Option<String>,
    /// Ordered/referenced `ProofTransition` steps belonging to this proof.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transition_refs: Vec<String>,
    /// Optional terminal `ProofState` endpoints (e.g. closed leaves or open frontiers).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminal_state_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub method_patterns_used: Vec<String>,
    /// Optional structured `Evidence` records linked to this proof (E3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formal_evidence_refs: Vec<String>,
    /// Optional `Inference` AND-hyperedges backing this proof (E4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inference_refs: Vec<String>,
}

/// Shared reusable method pattern (EMIR §7.5, E1.3), distinct from a
/// book-local `source_unit(kind = "method")`. Expandable `macro_refs` join in
/// E4; `promotion_status` is server-authored on [`SemanticEntity`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MethodPatternBody {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Binder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applicability_guards: Vec<GuardSpec>,
    pub input_contract: StructuredText,
    pub output_contract: StructuredText,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeleton_steps: Vec<OutlineStep>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance_refs: Vec<String>,
    /// Optional retrieval cues (hook E-H2); never replaces `applicability_guards`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trigger_cues: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_representations: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<ExclusionSpec>,
    /// Optional expandable `Macro` records implementing this method pattern (E4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macro_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_entities: Vec<String>,
}

/// Server-authored structural completeness of a shared `proof` entity.
/// Structural closure never implies `TrustRecord.proof = verified`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofCompleteness {
    OutlineOnly,
    TransitionPartial,
    TransitionClosed,
}

/// Server-authored promotion status of a shared `method_pattern` entity,
/// derived from the number of distinct independent instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MethodPromotionStatus {
    CandidateSingleInstance,
    PromotedMultiInstance,
}

/// What an Agent or user may write for a shared object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SemanticEntityDraft {
    pub semantic_kind: SemanticKind,
    #[serde(default)]
    pub home_theory: Option<String>,
    pub preferred_labels: Vec<PreferredLabel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub plain_label: Option<String>,
    #[serde(default)]
    pub conventions: Vec<Convention>,
    #[serde(default)]
    pub mathlib_baseline: Option<MathlibBaseline>,
    #[serde(default)]
    pub declaration: Option<Box<DeclarationBody>>,
    #[serde(default)]
    pub problem_schema: Option<Box<ProblemSchemaBody>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mathematical_object: Option<Box<MathematicalObjectBody>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Box<ProofBody>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_pattern: Option<Box<MethodPatternBody>>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Stored shared object: the draft plus server-authored trust and derived status.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SemanticEntity {
    #[serde(flatten)]
    pub draft: SemanticEntityDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural_completeness: Option<ProofCompleteness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promotion_status: Option<MethodPromotionStatus>,
    pub trust: TrustRecord,
}

// --------------------------------------------------------------- Alignment

/// EMIR §8.2 relations. There is deliberately no `same_as`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlignmentRelation {
    Expresses,
    Specializes,
    Generalizes,
    InstanceOf,
    RepresentationOf,
    LogicallyEquivalent,
    DefinitionallyEquivalent,
    ExactRealization,
    NotationFor,
    OverlapsWith,
    IncompatibleWith,
}

/// Review status of one alignment (EMIR §8.3). Different from the coarse
/// trust axis [`AlignmentStatus`], which is derived from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlignmentReviewStatus {
    Unmatched,
    RetrievedCandidate,
    ContextChecked,
    PartiallyAligned,
    Ambiguous,
    Disputed,
    Incompatible,
    FormallyRelated,
    SemanticallyReviewed,
    Accepted,
    Rejected,
    Superseded,
}

impl AlignmentReviewStatus {
    /// Values an Agent may write (contract S2.4).
    pub fn agent_writable(self) -> bool {
        matches!(
            self,
            Self::Unmatched
                | Self::RetrievedCandidate
                | Self::ContextChecked
                | Self::PartiallyAligned
                | Self::Ambiguous
                | Self::Disputed
                | Self::Incompatible
        )
    }

    /// Values only an explicit user review may set. `formally_related` is
    /// not open in the first slice; `rejected` / `superseded` are system.
    pub fn user_reviewable(self) -> bool {
        matches!(self, Self::SemanticallyReviewed | Self::Accepted) || self.agent_writable()
    }

    /// The fixed mapping to the trust axis (decision S13-3). The trust axis
    /// is never written directly.
    pub fn trust_axis(self) -> AlignmentStatus {
        match self {
            Self::Unmatched | Self::Rejected | Self::Superseded => AlignmentStatus::Unmatched,
            Self::RetrievedCandidate
            | Self::ContextChecked
            | Self::PartiallyAligned
            | Self::Ambiguous
            | Self::FormallyRelated => AlignmentStatus::Candidate,
            Self::SemanticallyReviewed => AlignmentStatus::Reviewed,
            Self::Accepted => AlignmentStatus::Accepted,
            Self::Disputed | Self::Incompatible => AlignmentStatus::Disputed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SourceContext {
    Scoped {
        dialect_scope: String,
    },
    /// Used when an `Alignment` originates from a shared `SemanticEntity` (E3.5).
    Theory {
        home_theory: String,
    },
    Uncontextualized {
        binding: UncontextualizedBinding,
        reason: String,
    },
}

/// Stable reference to one embedded `LocalSymbol` (`<dialect_scope>#sym/<symbol_id>`, E3.1).
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LocalSymbolRef {
    pub dialect_scope: String,
    pub symbol_id: String,
}

/// Source endpoint of an `Alignment` (E3.5): a `SourceSemanticUnit`,
/// `ExpressionCandidate`, or `SemanticEntity` id, or an addressable
/// `LocalSymbolRef` inside a `DialectScope`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AlignmentSource {
    Object(String),
    LocalSymbol(LocalSymbolRef),
}

impl AlignmentSource {
    pub fn anchor_object_id(&self) -> &str {
        match self {
            Self::Object(id) => id,
            Self::LocalSymbol(sym) => &sym.dialect_scope,
        }
    }

    pub fn symbol_id(&self) -> Option<&str> {
        match self {
            Self::Object(_) => None,
            Self::LocalSymbol(sym) => Some(&sym.symbol_id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UncontextualizedBinding {
    Uncontextualized,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParameterRole {
    StatementParameter,
    ProblemParameter,
}

/// "Statement n ↔ statement n+1": which statement or problem parameter
/// corresponds to which. Not a sequence index map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParameterMapEntry {
    pub source: String,
    pub target: String,
    pub role: ParameterRole,
    pub map: String,
    #[serde(default)]
    pub source_range: Option<String>,
    #[serde(default)]
    pub target_range: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Term-by-term correspondence of sequences (`f_k ↔ F_{k+shift}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TermIndexMapEntry {
    pub source: String,
    pub target: String,
    pub index_shift: i64,
    #[serde(default)]
    pub valid_for: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequiredAssumption {
    pub text: String,
    #[serde(default)]
    pub debt: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LostDirection {
    TargetHasSourceLacks,
    SourceHasTargetLacks,
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LostInformation {
    pub short: String,
    pub claim: String,
    pub direction: LostDirection,
    #[serde(default)]
    pub see_also: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AlignmentDraft {
    pub source: AlignmentSource,
    pub target: String,
    pub relation: AlignmentRelation,
    pub source_context: SourceContext,
    #[serde(default)]
    pub target_context: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_branches: Vec<String>,
    /// Optional `guard_id`s inside `target` (hook E-H1, symmetric with `target_branches`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_guards: Vec<String>,
    /// Optional reusable cross-dialect/cross-theory adapter (E3.4/E3.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theory_adapter: Option<String>,
    #[serde(default)]
    pub parameter_map: Vec<ParameterMapEntry>,
    #[serde(default)]
    pub term_index_map: Vec<TermIndexMapEntry>,
    #[serde(default)]
    pub required_assumptions: Vec<RequiredAssumption>,
    #[serde(default)]
    pub lost_information: Vec<LostInformation>,
    #[serde(default)]
    pub evidence_spans: Vec<String>,
    /// Optional structured `Evidence` records supporting this alignment (E3.5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
    pub status: AlignmentReviewStatus,
    #[serde(default)]
    pub map_label: Option<String>,
    #[serde(default)]
    pub plain_note: Option<String>,
}

/// Who last changed an alignment's review status or a debt's settlement,
/// and why. Server-authored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewMark {
    pub by: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alignment {
    #[serde(flatten)]
    pub draft: AlignmentDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<ReviewMark>,
    pub trust: TrustRecord,
}

// -------------------------------------------------------------------- Debt

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DebtKind {
    ParseDebt,
    ScopeDebt,
    TypingDebt,
    AssumptionDebt,
    AlignmentDebt,
    FormalizationDebt,
    ProofDebt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DebtStatus {
    Open,
    ClaimedPaid,
    Paid,
    Waived,
    Obsolete,
}

impl DebtStatus {
    /// An Agent writes at most `claimed_paid` (decision S13-1).
    pub fn agent_writable(self) -> bool {
        matches!(self, Self::Open | Self::ClaimedPaid)
    }
    pub fn is_outstanding(self) -> bool {
        matches!(self, Self::Open | Self::ClaimedPaid)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FailureMode {
    Theorem,
    Statement,
    Route,
    Step,
    Branch,
    Transport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaidByRef {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebtDraft {
    pub debt_kind: DebtKind,
    pub attached_to: String,
    pub status: DebtStatus,
    pub obligation: String,
    pub quantifier: String,
    pub failure_mode: FailureMode,
    #[serde(default)]
    pub failure_note: Option<String>,
    #[serde(default)]
    pub evidence_spans: Vec<String>,
    #[serde(default)]
    pub paid_by: Vec<PaidByRef>,
    #[serde(default)]
    pub payoff_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DebtRecord {
    #[serde(flatten)]
    pub draft: DebtDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<ReviewMark>,
}

// ------------------------------------------------------------ DialectScope

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScopeApplication {
    /// The anchor unit and every descendant along its parent chain.
    AnchorSubtree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LocalSymbolRole {
    Sequence,
    Series,
    Polynomial,
    Function,
    Operator,
    Variable,
    Index,
    Constant,
    Overloaded,
    Notation,
    Binder,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalSymbolEntry {
    /// Scope-unique addressable key (`<dialect_scope>#sym/<symbol_id>`, E3.1).
    /// When omitted on write, derived deterministically by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_id: Option<String>,
    pub symbol: String,
    pub role: LocalSymbolRole,
    pub meaning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduced_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_type_candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialectScopeDraft {
    pub label: String,
    pub anchor_unit: String,
    pub applies_to: ScopeApplication,
    /// Optional parent `DialectScope` (E3; cycles blocked with `scope_cycle`).
    #[serde(default)]
    pub parent_scope: Option<String>,
    #[serde(default)]
    pub introduced_by_unit: Option<String>,
    pub conventions: Vec<Convention>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_symbols: Vec<LocalSymbolEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialectScope {
    #[serde(flatten)]
    pub draft: DialectScopeDraft,
}

// ------------------------------------------------------ RepresentationCore

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepresentationOperation {
    pub name: String,
    pub signature: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepresentationCoreDraft {
    pub home_theory: String,
    pub preferred_labels: Vec<PreferredLabel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub plain_label: Option<String>,
    pub carrier: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub represented_object: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binders: Vec<Binder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<RepresentationOperation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invariants_and_domain: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conventions: Vec<Convention>,
    #[serde(default)]
    pub mathlib_baseline: Option<MathlibBaseline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_entities: Vec<String>,
    /// Optional default `OperationalProfile` bound to this core (E3.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepresentationCore {
    #[serde(flatten)]
    pub draft: RepresentationCoreDraft,
    pub trust: TrustRecord,
}

// --------------------------------------------------- RepresentationBinding

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SymbolBindingEntry {
    /// Optional stable `symbol_id` referencing `dialect_scope.local_symbols[]` (hook E-H3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_id: Option<String>,
    pub local_symbol: String,
    pub target_expr: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<LocalSymbolRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepresentationBindingDraft {
    pub dialect_scope: String,
    pub representation: String,
    pub symbol_map: Vec<SymbolBindingEntry>,
    /// Optional reusable `TheoryAdapter` (E3.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theory_adapter: Option<String>,
    /// Optional `OperationalProfile` for `representation` (E3.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operational_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub index_and_domain_adaptations: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_information: Vec<LostInformation>,
    #[serde(default)]
    pub evidence_spans: Vec<String>,
    /// Optional structured `Evidence` records supporting this binding (E3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
    pub status: AlignmentReviewStatus,
    #[serde(default)]
    pub map_label: Option<String>,
    #[serde(default)]
    pub plain_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepresentationBinding {
    #[serde(flatten)]
    pub draft: RepresentationBindingDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<ReviewMark>,
    pub trust: TrustRecord,
}

// ------------------------------------------------ Proof-local layer (E2)

fn default_explicitness() -> Explicitness {
    Explicitness::Explicit
}

/// Stable reference to one embedded `LocalAssumption` (`<proof_context>#asm/<assumption_id>`).
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LocalAssumptionRef {
    pub proof_context: String,
    pub assumption_id: String,
}

/// Addressable assumption embedded in [`ProofContextDraft::introduced_assumptions`]
/// (E2.1a, EMIR §6.5). Never leaks across sibling branches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalAssumption {
    pub assumption_id: String,
    pub surface_statement: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    #[serde(default = "default_explicitness")]
    pub explicitness: Explicitness,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
}

/// Immutable proof-context delta (E2.1, EMIR §6.5 / §11.3 invariant 18).
/// Only `create` and `retire` are permitted; modifying assumptions spawns a new
/// branch context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProofContextDraft {
    #[serde(default)]
    pub parent_context: Option<String>,
    pub dialect_scope: String,
    #[serde(default)]
    pub representation_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub introduced_locals: Vec<Binder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub introduced_assumptions: Vec<LocalAssumption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discharged_assumptions: Vec<LocalAssumptionRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored proof context: the immutable delta plus server-authored canonical hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofContext {
    #[serde(flatten)]
    pub draft: ProofContextDraft,
    pub effective_context_hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofStateKind {
    Open,
    Closed,
}

/// Immutable proof state binding a [`ProofContext`] to its current goal list
/// (E2.2, EMIR §6.6). Only `create` and `retire` are permitted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProofStateDraft {
    pub context: String,
    pub state_kind: ProofStateKind,
    #[serde(default)]
    pub goals: Vec<String>,
    #[serde(default)]
    pub representation_binding: Option<String>,
    #[serde(default)]
    pub source_unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored proof state. Even `state_kind = "closed"` keeps server-authored
/// `trust.proof = none` until a formal checker writes a verification record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProofState {
    #[serde(flatten)]
    pub draft: ProofStateDraft,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofTransitionKind {
    Rewrite,
    CaseSplit,
    Apply,
    Introduce,
    TransportStep,
    Close,
    Other,
}

/// Single-step variable instantiation record (optional structural hook E-H3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstantiationEntry {
    pub binder: String,
    pub value_expr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Direction in which a `ProofTransition` invokes a `Transport` contract (E4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransportDirection {
    Forward,
    Reverse,
}

/// Optional reference from a `ProofTransition` to the `Transport` it witnesses
/// or applies, enabling deterministic unidirectional-reversal checks (E4.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransportStepRef {
    pub transport: String,
    pub direction: TransportDirection,
    /// Optional explicit inverse `Transport` (with reversed endpoints) when
    /// running `direction = reverse` on a non-equivalence transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse_transport: Option<String>,
}

/// Neutral proof transition prior to D/T/X classification (E2.3, EMIR §6.5).
/// `transition_kind`, `input_states`, and `output_states` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProofTransitionDraft {
    pub transition_kind: ProofTransitionKind,
    pub input_states: Vec<String>,
    #[serde(default)]
    pub output_states: Vec<String>,
    pub operator_label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_assumptions: Vec<LocalAssumptionRef>,
    /// Optional single-step binder instantiations (hook E-H3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instantiations: Vec<InstantiationEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discharges_assumptions: Vec<LocalAssumptionRef>,
    #[serde(default)]
    pub source_unit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
    /// Optional reference to a `Transport` contract (E4.2 reversal check).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_ref: Option<TransportStepRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored proof transition. Missing formal certificates never block creation;
/// `trust.proof` stays `none`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProofTransition {
    #[serde(flatten)]
    pub draft: ProofTransitionDraft,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExpressionCandidateStatus {
    Parsed,
    Disambiguated,
    /// Server-issued only after formal typechecking; forbidden in Agent drafts.
    Typechecked,
    Rejected,
}

impl ExpressionCandidateStatus {
    pub fn agent_writable(self) -> bool {
        matches!(self, Self::Parsed | Self::Disambiguated | Self::Rejected)
    }
}

/// Expression candidate with dialect/context provenance (E2.4, EMIR §6.7).
/// `dialect_scope`, `proof_context`, and `surface_latex` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExpressionCandidateDraft {
    pub surface_latex: String,
    pub dialect_scope: String,
    #[serde(default)]
    pub proof_context: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_spans: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbol_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed_ast_artifact: Option<String>,
    pub candidate_status: ExpressionCandidateStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored expression candidate; `typed_ast_artifact` and `typecheck_evidence`
/// are server-authored only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExpressionCandidate {
    #[serde(flatten)]
    pub draft: ExpressionCandidateDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed_ast_artifact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typecheck_evidence: Option<String>,
    pub trust: TrustRecord,
}

// ------------------------------- Evidence, profiles & adapters (E3)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    SourceQuote,
    Computation,
    Counterexample,
    LlmAnalysis,
    /// System-issued only (forbidden in Agent proposals).
    ParserOutput,
    Typecheck,
    KernelCertificate,
    /// User-issued only (forbidden in Agent proposals).
    HumanReview,
}

impl EvidenceKind {
    pub fn agent_proposable(self) -> bool {
        !matches!(self, Self::ParserOutput | Self::HumanReview)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RefutationScope {
    Step,
    Branch,
    TransportDirection,
    Adapter,
    Statement,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptRefKind {
    SageReceipt,
    LeanReceipt,
    Scene,
    Sketch,
}

/// Reference to a server-issued receipt or visualization artifact.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ReceiptRef {
    pub kind: ReceiptRefKind,
    pub id: String,
    /// Optional managed Lean profile id when looking up a `lean_receipt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
}

/// Concrete counterexample witness summary (E3.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WitnessSummary {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub assignment: std::collections::BTreeMap<String, String>,
    pub expected_if_valid: String,
    pub actual: String,
}

/// Structured evidence record bridging sources, counterexamples, and verified
/// computation/kernel receipts onto the map (E3.2, EMIR §9.1).
/// `evidence_kind`, `receipt_refs`, `source_spans`, `refutation_scope`,
/// `broken_guards`, and `witness_summary` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceDraft {
    pub evidence_kind: EvidenceKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supports: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refutation_scope: Option<RefutationScope>,
    /// Optional `guard_id`s inside `supports` targeted by a counterexample (hook E-H1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broken_guards: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness_summary: Option<WitnessSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_spans: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipt_refs: Vec<ReceiptRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caveats: Vec<String>,
}

/// Stored evidence record. `verification_tag` and `trust` are server-authored;
/// creating or accepting an `Evidence` record never silently raises `trust.proof`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    #[serde(flatten)]
    pub draft: EvidenceDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_tag: Option<String>,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ProfileGranularity {
    #[serde(rename = "L0")]
    L0,
    #[serde(rename = "L1")]
    L1,
    #[serde(rename = "L2")]
    L2,
    #[serde(rename = "custom")]
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProfileAudienceKind {
    LearnerIntro,
    LearnerProof,
    CasProbe,
    LeanKernel,
    General,
}

/// Task/granularity/cost profile attached to one `RepresentationCore` (E3.3).
/// `representation_core` and `granularity` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationalProfileDraft {
    pub representation_core: String,
    pub label: String,
    pub granularity: ProfileGranularity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience_kind: Option<ProfileAudienceKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preferred_operators: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Stored operational profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationalProfile {
    #[serde(flatten)]
    pub draft: OperationalProfileDraft,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AdapterDirectionality {
    OneWay,
    PartialBidirectional,
    Bidirectional,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssumptionStrengthChange {
    Preserved,
    Weakened,
    Strengthened,
    Incompatible,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdapterSymbolMapEntry {
    pub source_symbol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_symbol_id: Option<String>,
    pub target_expr: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdapterAssumptionMapEntry {
    pub source_assumption: String,
    pub target_assumption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength_change: Option<AssumptionStrengthChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdapterException {
    pub case: StructuredText,
    pub reason: String,
}

/// Reusable cross-dialect / cross-theory adapter (E3.4, EMIR §8.5).
/// `source`, `target_theory`, and `directionality` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TheoryAdapterDraft {
    pub label: String,
    /// `DialectScope` or `SemanticEntity(theory)`.
    pub source: String,
    /// `SemanticEntity(theory)`.
    pub target_theory: String,
    pub directionality: AdapterDirectionality,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbol_map: Vec<AdapterSymbolMapEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumption_map: Vec<AdapterAssumptionMapEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_guards: Vec<GuardSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inverse_guards: Vec<GuardSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserved_properties: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_information: Vec<LostInformation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<AdapterException>,
    /// `Evidence` or `SourceSpan` ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored theory adapter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TheoryAdapter {
    #[serde(flatten)]
    pub draft: TheoryAdapterDraft,
    pub trust: TrustRecord,
}

// ------------------------------------------------------------ E4: D / T / X

/// Fixed aggregation operator of an `Inference` AND-hyperedge (E4.1).
/// Multiple `Inference` records sharing a `conclusion` form an OR choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum InferenceAggregation {
    #[serde(rename = "AND")]
    And,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InferenceLevel {
    TacticLevel,
    KernelLevel,
    MacroLevel,
}

/// Server-authored certification status of an [`InferenceRecord`].
/// Never raises `TrustRecord.proof` by itself; proposals cannot set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InferenceCertificationStatus {
    Candidate,
    Certified,
}

/// Fixed-representation AND-inference hyperedge (`D`, E4.1, RDTX §8).
/// `representation`, `conclusion`, `premises`, and `aggregation` are identity fields.
/// Search direction is `goal_to_premises`; certificate direction is `premises_to_goal`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InferenceDraft {
    pub representation: String,
    pub conclusion: String,
    #[serde(default)]
    pub premises: Vec<String>,
    pub aggregation: InferenceAggregation,
    pub level: InferenceLevel,
    pub operator_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness_transition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expands_to: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored AND-inference hyperedge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InferenceRecord {
    #[serde(flatten)]
    pub draft: InferenceDraft,
    pub certification_status: InferenceCertificationStatus,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransportTier {
    GoalReduction,
    Embedding,
    Equivalence,
    TheoryMorphism,
    HeuristicAnalogy,
}

/// Server-authored verification status of a [`TransportRecord`] derived from
/// `rebuild_evidence_refs` (never `verified` without a `kernel_certificate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransportVerificationStatus {
    UnverifiedCandidate,
    ComputationChecked,
    Verified,
}

/// Cross-representation transport contract (`T`, E4.2, RDTX §9, E-D1 Option A).
/// `source_representation`, `target_representation`, and `transport_tier` are identity fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransportDraft {
    pub label: String,
    pub source_representation: String,
    pub target_representation: String,
    pub transport_tier: TransportTier,
    pub forward_map: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse_map: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_schema: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_schema: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preconditions: Vec<GuardSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserved_invariants: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_information: Vec<LostInformation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<ExclusionSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rebuild_evidence_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reverse_evidence_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub witness_transitions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_note: Option<String>,
}

/// Stored cross-representation transport contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransportRecord {
    #[serde(flatten)]
    pub draft: TransportDraft,
    pub verification_status: TransportVerificationStatus,
    pub trust: TrustRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MacroExtensionKind {
    Definitional,
    Propositional,
    Witness,
    Interface,
    Bridge,
    Schema,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MacroScope {
    LocalProof,
    Document,
    Theory,
    Library,
    Global,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MacroExpansionRefKind {
    ProofTransition,
    Inference,
    Transport,
    Evidence,
}

/// Typed reference inside [`MacroDraft::expansion_refs`].
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct MacroExpansionRef {
    pub kind: MacroExpansionRefKind,
    pub id: String,
}

/// Non-validity utility notes on a [`MacroDraft`] (kept separate from validity).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MacroValueNotes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pedagogical_note: Option<String>,
}

/// Server-authored validity axis of a [`MacroRecord`], derived from attached
/// open debts and `kernel_certificate` evidence across the macro and its expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MacroValidity {
    Unverified,
    OpenDebt,
    Verified,
}

/// Expandable reusable macro (`X`, E4.3, RDTX §10).
/// `extension_kind`, `parameters`, and `contract` are identity fields.
/// `ExtensionEvent` is derived from revision provenance; `reuse_sites` is derived
/// on read from active `Inference.macro_ref` references.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MacroDraft {
    pub label: String,
    pub extension_kind: MacroExtensionKind,
    #[serde(default)]
    pub parameters: Vec<Binder>,
    pub contract: StructuredText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expansion_refs: Vec<MacroExpansionRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_boundary_note: Option<String>,
    /// Optional retrieval cues (hook E-H2); never replaces `contract`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trigger_cues: Vec<StructuredText>,
    pub scope: MacroScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_notes: Option<MacroValueNotes>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
}

/// Stored expandable macro record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MacroRecord {
    #[serde(flatten)]
    pub draft: MacroDraft,
    pub validity: MacroValidity,
    pub trust: TrustRecord,
}

/// Default trust of a newly proposed semantic object (contract S7): nothing
/// is promoted by proposing or accepting. `alignment` comes from
/// [`AlignmentReviewStatus::trust_axis`] for alignments and is `Unmatched`
/// otherwise.
pub fn semantic_trust(alignment: AlignmentStatus, actor: &ActorRef) -> TrustRecord {
    TrustRecord::new(
        ProvenanceStatus::Located,
        ParseStatus::Raw,
        SegmentationStatus::Proposed,
        TypingStatus::Unchecked,
        ProofStatus::None,
        alignment,
        CurationStatus::Raw,
        Confidence::new(0.0).expect("zero confidence is valid"),
        vec![],
        vec![actor.clone()],
    )
}

#[cfg(test)]
mod tests;
