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

/// Shared proof route (EMIR §7.1/§7.3, E1.2 + E2), distinct from a book-local
/// `source_unit(kind = "proof")`. `formal_evidence_refs` joins in E3.
/// `structural_completeness` is server-authored on [`SemanticEntity`].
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
    Uncontextualized {
        binding: UncontextualizedBinding,
        reason: String,
    },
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
    pub source: String,
    pub target: String,
    pub relation: AlignmentRelation,
    pub source_context: SourceContext,
    #[serde(default)]
    pub target_context: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_branches: Vec<String>,
    #[serde(default)]
    pub parameter_map: Vec<ParameterMapEntry>,
    #[serde(default)]
    pub term_index_map: Vec<TermIndexMapEntry>,
    #[serde(default)]
    pub required_assumptions: Vec<RequiredAssumption>,
    #[serde(default)]
    pub lost_information: Vec<LostInformation>,
    pub evidence_spans: Vec<String>,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalSymbolEntry {
    pub symbol: String,
    pub role: LocalSymbolRole,
    pub meaning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_spans: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialectScopeDraft {
    pub label: String,
    pub anchor_unit: String,
    pub applies_to: ScopeApplication,
    /// Always null in the first slice (no inheritance tree).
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub index_and_domain_adaptations: Vec<StructuredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_information: Vec<LostInformation>,
    pub evidence_spans: Vec<String>,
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
