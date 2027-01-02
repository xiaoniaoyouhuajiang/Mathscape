//! Closed `gym/1` JSON-RPC 2.0 wire types, 6-domain `PublicProblem` projections,
//! Reader/Teacher packet types, and anti-spoiler / hygiene validators.
//!
//! Matches `schemas/gym_v1.schema.json` (single source of truth from Task A).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    digest::{ContentHash, canonical_json_sha256, reject_code_keys},
    error::GymContractError,
    types::{DomainTask, ExactRational, SeedU64},
};

/// Keys strictly forbidden anywhere inside a `ReaderPacket` or learner-facing view.
/// Mirrors `synthesis/gym/verifiers.py::FORBIDDEN_READER_KEYS`.
pub const FORBIDDEN_READER_KEYS: &[&str] = &[
    "teacher",
    "teacher_packet",
    "certificate",
    "certificates",
    "proof",
    "proofs",
    "conclusion",
    "conclusions",
    "generator_ref",
    "generator",
    "answer",
    "answer_digest",
    "reference_answer",
    "target_label",
    "verdict",
    "review",
    "hints",
    "progressive_hints",
];

/// Academic jargon tokens strictly forbidden in Review Stages 1..=3.
/// Mirrors `synthesis/gym/verifiers.py::FORBIDDEN_BEFORE_STAGE_4_RE`.
pub const FORBIDDEN_BEFORE_STAGE_4_TOKENS: &[&str] = &[
    "Farkas",
    "farkas",
    "对偶",
    "风险中性",
    "无套利",
    "套利",
    "鞅",
    "状态价格",
    "最小割",
    "最大流",
    "线性规划",
    "LP",
    "单纯形",
    "SOS",
    "平方和分解",
    "半正定",
    "正定",
    "SDP",
    "Gram",
    "Positivstellensatz",
    "齐次",
    "量纲",
    "柯西",
    "均值不等式",
    "矩阵",
    "向量",
    "特征",
    "秩",
    "核空间",
    "零空间",
    "不动点",
    "奇环",
    "可观性",
    "RDTX",
    "引理",
    "定理",
];

/// The 6 JSON-RPC 2.0 methods exposed by the `gym/1` resident worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum GymMethod {
    #[serde(rename = "gym.hello")]
    Hello,
    #[serde(rename = "gym.sample")]
    Sample,
    #[serde(rename = "gym.solve")]
    Solve,
    #[serde(rename = "gym.verify")]
    Verify,
    #[serde(rename = "gym.review")]
    Review,
    #[serde(rename = "gym.judge")]
    Judge,
}

impl GymMethod {
    pub const ALL: [Self; 6] = [
        Self::Hello,
        Self::Sample,
        Self::Solve,
        Self::Verify,
        Self::Review,
        Self::Judge,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hello => "gym.hello",
            Self::Sample => "gym.sample",
            Self::Solve => "gym.solve",
            Self::Verify => "gym.verify",
            Self::Review => "gym.review",
            Self::Judge => "gym.judge",
        }
    }
}

/// Host error channel classification (`proposal.md` §03, §06 `F5`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GymErrorChannel {
    /// Request rejected cleanly; resident worker remains healthy and reusable.
    ProtocolRecoverable,
    /// Framing, encoding, or frame-limit violation; host MUST recycle/restart the worker.
    ProtocolRestartWorker,
    /// Protocol major version mismatch or missing required runtime capability; disable affected capability.
    CapabilityOrVersionMismatch,
    /// Domain-level rejection (`invalid_input` / `unsupported`) delivered on the success channel.
    DomainRejection,
    /// Mathematical solver could not decide (`unknown`); NEVER coerced to `false` or ambiguous.
    MathUnknown,
}

/// Classify a JSON-RPC error code + `reason_code` into host recovery semantics.
pub fn classify_rpc_error(code: i32, reason_code: &str) -> GymErrorChannel {
    match (code, reason_code) {
        (-32002, _) | (-32602, "unsupported_protocol_major") => {
            GymErrorChannel::CapabilityOrVersionMismatch
        }
        (-32001, _) | (-32700, "invalid_utf8") => GymErrorChannel::ProtocolRestartWorker,
        (-32700 | -32600 | -32601 | -32602, _) => GymErrorChannel::ProtocolRecoverable,
        _ => GymErrorChannel::ProtocolRestartWorker,
    }
}

/// Closed JSON-RPC 2.0 request envelope (`gym/1` requires non-empty string `id`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: String,
    pub method: GymMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// Closed JSON-RPC 2.0 success response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JsonRpcSuccessResponse<T> {
    pub jsonrpc: String,
    pub id: String,
    pub result: T,
}

/// Structured error metadata carrying `reason_code`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JsonRpcErrorData {
    pub reason_code: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Closed JSON-RPC 2.0 error object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JsonRpcErrorObject {
    pub code: i32,
    pub message: String,
    pub data: JsonRpcErrorData,
}

/// Closed JSON-RPC 2.0 error response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JsonRpcErrorResponse {
    pub jsonrpc: String,
    pub id: Option<String>,
    pub error: JsonRpcErrorObject,
}

/// Strictly mutually-exclusive JSON-RPC 2.0 response (`result` XOR `error`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum JsonRpcResponse<T> {
    Success(JsonRpcSuccessResponse<T>),
    Error(JsonRpcErrorResponse),
}

// ============================================================================
// Six-domain `PublicProblem` typed projections (`DomainInput`)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinearObservationPublic {
    pub field: String,
    #[serde(rename = "A")]
    pub a: Vec<Vec<ExactRational>>,
    pub y: Vec<ExactRational>,
    pub c: Vec<ExactRational>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AffineOrbitPublic {
    pub field: String,
    #[serde(rename = "L")]
    pub l: i64,
    #[serde(rename = "M")]
    pub m: i64,
    #[serde(rename = "B")]
    pub b: i64,
    pub initial: i64,
    #[serde(rename = "N")]
    pub n: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimeObservationPublic {
    pub field: String,
    #[serde(rename = "A")]
    pub a: Vec<Vec<ExactRational>>,
    #[serde(rename = "P")]
    pub p: Vec<Vec<ExactRational>>,
    pub y: Vec<Vec<ExactRational>>,
    pub c: Vec<ExactRational>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MatrixGoal {
    Basis,
    Metric,
    Energy,
    Gain,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixOrbitPublic {
    pub field: String,
    #[serde(rename = "M")]
    pub m: Vec<Vec<ExactRational>>,
    pub goal: MatrixGoal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tau: Option<ExactRational>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "skin", rename_all = "snake_case")]
pub enum DualityFarkasPublic {
    Arbitrage {
        field: String,
        payoffs: Vec<Vec<ExactRational>>,
        prices: Vec<ExactRational>,
    },
    Flow {
        field: String,
        n: u32,
        source: u32,
        sink: u32,
        edges: Vec<(u32, u32, ExactRational)>,
        target: ExactRational,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum InequalityDomain {
    #[serde(rename = "R")]
    Reals,
    #[serde(rename = "R_>=0")]
    NonNegativeReals,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InequalityAssumptionKind {
    Eq,
    Ge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InequalityAssumption {
    pub kind: InequalityAssumptionKind,
    pub poly: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InequalityGoal {
    Decide,
    Tightness,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InequalityTightnessPublic {
    pub field: String,
    pub vars: Vec<String>,
    pub domain: InequalityDomain,
    pub assumptions: Vec<InequalityAssumption>,
    pub lhs: String,
    pub rhs: String,
    pub goal: InequalityGoal,
}

/// Closed tagged enum of the 6 `gym/1` public mathematical problem inputs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "task")]
pub enum DomainInput {
    #[serde(rename = "linear_observation/v1")]
    Linear(LinearObservationPublic),
    #[serde(rename = "affine_orbit/v1")]
    Affine(AffineOrbitPublic),
    #[serde(rename = "time_observation/v1")]
    Time(TimeObservationPublic),
    #[serde(rename = "matrix_orbit/v1")]
    Matrix(MatrixOrbitPublic),
    #[serde(rename = "duality_farkas/v1")]
    Duality(DualityFarkasPublic),
    #[serde(rename = "inequality_tightness/v1")]
    Tightness(InequalityTightnessPublic),
}

impl DomainInput {
    /// Return the closed `DomainTask` variant corresponding to this public problem.
    pub const fn domain_task(&self) -> DomainTask {
        match self {
            Self::Linear(_) => DomainTask::LinearObservationV1,
            Self::Affine(_) => DomainTask::AffineOrbitV1,
            Self::Time(_) => DomainTask::TimeObservationV1,
            Self::Matrix(_) => DomainTask::MatrixOrbitV1,
            Self::Duality(_) => DomainTask::DualityFarkasV1,
            Self::Tightness(_) => DomainTask::InequalityTightnessV1,
        }
    }

    /// Return the field identifier (`"Q"` for all `gym/1` domains).
    pub fn field(&self) -> &str {
        match self {
            Self::Linear(v) => &v.field,
            Self::Affine(v) => &v.field,
            Self::Time(v) => &v.field,
            Self::Matrix(v) => &v.field,
            Self::Duality(
                DualityFarkasPublic::Arbitrage { field, .. }
                | DualityFarkasPublic::Flow { field, .. },
            ) => field,
            Self::Tightness(v) => &v.field,
        }
    }
}

// ============================================================================
// Runtime manifest, Hello, Sample, Solve, Verify, Review, Judge
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackendKind {
    Sagemath,
    SympyFallback,
    PurePython,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReproLevel {
    ByteReplay,
    MathReverify,
    ModelReproduce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeCapabilities {
    pub sagemath: bool,
    pub sympy: bool,
    pub numpy: bool,
    pub scipy: bool,
    pub cvxopt: bool,
    pub z3: bool,
    pub egglog: bool,
    pub sage_cross_check: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeManifest {
    pub schema: String,
    pub protocol: String,
    pub core_version: String,
    pub core_sha256: ContentHash,
    pub verifier_sha256: ContentHash,
    pub schema_sha256: ContentHash,
    pub backend_kind: BackendKind,
    pub backend_version: String,
    pub python_version: String,
    pub os_arch: String,
    pub dependencies: BTreeMap<String, String>,
    pub capabilities: RuntimeCapabilities,
    pub rng_algorithm: String,
    pub policy_version: String,
    pub repro_levels: Vec<ReproLevel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DomainDescriptor {
    pub schema: String,
    pub task: DomainTask,
    pub domain_id: String,
    pub title: String,
    pub floor: String,
    pub goals: Vec<String>,
    pub answer_formats: BTreeMap<String, Value>,
    pub supported_edits: Vec<String>,
    pub witness_ops: Vec<String>,
    pub scopes: Vec<String>,
    pub review_version: String,
    pub generators: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeneratorKind {
    Builtin,
    DeclarativeRecipe,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeneratorManifest {
    pub schema: String,
    pub generator_ref: String,
    pub version: String,
    pub domain_task: DomainTask,
    pub kind: GeneratorKind,
    pub param_schema: BTreeMap<String, Value>,
    pub required_capabilities: Vec<String>,
    pub supports_cursor: bool,
    pub determinism: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WireLimits {
    pub default_max_frame_bytes: u64,
    pub min_max_frame_bytes: u64,
    pub max_sample_count: u32,
    pub max_group_items: u32,
    pub max_actions_default: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelloParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_frame_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_capabilities: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelloResult {
    pub schema: String,
    pub protocol: String,
    pub protocol_major: u32,
    pub max_frame_bytes: u64,
    pub runtime: RuntimeManifest,
    pub domains: Vec<DomainDescriptor>,
    pub generators: Vec<GeneratorManifest>,
    pub limits: WireLimits,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidateItem {
    pub item_id: String,
    pub public: DomainInput,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidateGroup {
    pub schema: String,
    pub group_id: String,
    pub domain_task: DomainTask,
    pub generator_ref: String,
    pub seed: SeedU64,
    pub candidate_index: u64,
    pub items: Vec<CandidateItem>,
    pub contrast_spec: BTreeMap<String, Value>,
    pub features: BTreeMap<String, Value>,
    pub semantic_key: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SampleParams {
    pub generator_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<BTreeMap<String, Value>>,
    pub seed: SeedU64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<BTreeMap<String, Value>>,
}

impl SampleParams {
    /// Reject any executable-code key anywhere in `params` or `limits` before forwarding.
    pub fn validate_no_code_injection(&self) -> Result<(), GymContractError> {
        if let Some(params) = &self.params {
            let val = Value::Object(params.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
            reject_code_keys(&val, "$.params")?;
        }
        if let Some(limits) = &self.limits {
            let val = Value::Object(limits.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
            reject_code_keys(&val, "$.limits")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SampleResult {
    pub schema: String,
    pub generator_ref: String,
    pub seed: SeedU64,
    pub start: u64,
    pub next_cursor: u64,
    pub attempted: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub rejection_counts: BTreeMap<String, u64>,
    pub groups: Vec<CandidateGroup>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolveLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_actions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolveParams {
    pub public: DomainInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SolveLimits>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Unknown,
    Unsupported,
    InvalidInput,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerificationResult {
    pub schema: String,
    pub status: VerificationStatus,
    pub domain_task: String,
    pub conclusion: Option<BTreeMap<String, Value>>,
    pub scope: Option<String>,
    pub certificate: Option<BTreeMap<String, Value>>,
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<BTreeMap<String, Value>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerifyVerdict {
    Accepted,
    Rejected,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyParams {
    pub public: DomainInput,
    pub witness: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyResult {
    pub schema: String,
    pub verdict: VerifyVerdict,
    /// Invariant: rejecting a witness NEVER disproves the proposition (`false`).
    pub disproves_proposition: bool,
    pub domain_task: DomainTask,
    pub reason_code: Option<String>,
    pub conclusion: Option<BTreeMap<String, Value>>,
    pub scope: Option<String>,
    pub certificate: Option<BTreeMap<String, Value>>,
}

impl VerifyResult {
    /// Enforce the `gym/1` invariant that `disproves_proposition` is strictly `false`.
    pub fn validate_invariants(&self) -> Result<(), GymContractError> {
        if self.schema != "gym-verify/1" {
            return Err(GymContractError::SchemaViolation(format!(
                "unexpected verify schema: {}",
                self.schema
            )));
        }
        if self.disproves_proposition {
            return Err(GymContractError::SchemaViolation(
                "disproves_proposition must always be false".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PredictionVerdict {
    Correct,
    Incorrect,
    Unknown,
    NotProvided,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WitnessVerdict {
    Accepted,
    Rejected,
    Unknown,
    NotProvided,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LearnerJudgeProjection {
    pub status: VerificationStatus,
    pub prediction_verdict: PredictionVerdict,
    pub witness_verdict: WitnessVerdict,
    pub scope: Option<String>,
    pub reason_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JudgeParams {
    pub public: DomainInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prediction: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<SolveLimits>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JudgeResult {
    pub schema: String,
    pub status: VerificationStatus,
    pub domain_task: String,
    pub prediction_verdict: PredictionVerdict,
    pub witness_verdict: WitnessVerdict,
    pub scope: Option<String>,
    pub reason_code: Option<String>,
    pub solved: VerificationResult,
    pub witness_result: Option<VerifyResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_feedback: Option<BTreeMap<String, Value>>,
    pub learner_projection: LearnerJudgeProjection,
}

// ============================================================================
// Reveal Policy, 5-Stage Review, ReaderPacket, TeacherPacket, GateACheck
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealPolicy {
    pub single_item_feedback: String,
    pub hint_mode: String,
    pub group_review_requires: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnlockDependencyKind {
    SingleItemFeedback,
    ProgressiveHint,
    GroupReviewStage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnlockDependency {
    pub block_id: String,
    pub kind: UnlockDependencyKind,
    pub requires_items: Vec<String>,
    pub affected_item_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marks_exposed: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FactEntry {
    pub fact_id: String,
    pub item_id: Option<String>,
    pub label: String,
    pub value: String,
    pub source_ref: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewStage {
    pub stage_index: u8,
    pub block_id: String,
    pub title: String,
    pub text: String,
    pub fact_ids: Vec<String>,
    pub affected_item_ids: Vec<String>,
    pub requires_unlocked_items: Vec<String>,
    pub data: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewManifest {
    pub schema: String,
    pub review_version: String,
    pub domain_task: DomainTask,
    pub item_ids: Vec<String>,
    pub contrast_spec: BTreeMap<String, Value>,
    pub facts: Vec<FactEntry>,
    pub stages: Vec<ReviewStage>,
    pub item_hints: BTreeMap<String, Vec<String>>,
    pub reveal_policy: RevealPolicy,
    pub unlock_dependencies: Vec<UnlockDependency>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PacketOrigin {
    Builtin,
    Experiment,
}

/// One learner-visible item inside a `ReaderPacket` (zero secrets / answers / hints).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaderItem {
    pub item_id: String,
    pub prompt_title: String,
    pub statement: String,
    pub public: DomainInput,
    pub answer_format: BTreeMap<String, Value>,
    pub hint_count: u8,
}

/// Learner-facing `gym-reader-packet/1` artifact.
///
/// Structurally CANNOT hold `TeacherPacket`, certificates, generator names,
/// reference answer digests, or progressive hint texts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaderPacket {
    pub schema: String,
    pub packet_id: String,
    pub origin: PacketOrigin,
    pub experimental: bool,
    pub group_id: String,
    pub domain_task: DomainTask,
    pub review_version: String,
    pub items: Vec<ReaderItem>,
    pub reveal_policy: RevealPolicy,
    pub unlock_dependencies: Vec<UnlockDependency>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TeacherItem {
    pub item_id: String,
    pub conclusion: BTreeMap<String, Value>,
    pub scope: String,
    pub certificate: BTreeMap<String, Value>,
    pub certificate_sha256: ContentHash,
}

/// Host-only `gym-teacher-packet/1` artifact (never exposed wholesale to Learner UI).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TeacherPacket {
    pub schema: String,
    pub packet_id: String,
    pub origin: PacketOrigin,
    pub policy_version: String,
    pub reader_canonical_sha256: ContentHash,
    pub domain_task: DomainTask,
    pub generator_ref: Option<String>,
    pub seed: Option<SeedU64>,
    pub candidate_index: Option<u64>,
    pub items: Vec<TeacherItem>,
    pub review: ReviewManifest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GateACheck {
    pub schema: String,
    pub policy_version: String,
    pub passed: bool,
    pub failures: Vec<String>,
}

// ============================================================================
// Pure anti-spoiler, hygiene, and packet-pair binding validators
// ============================================================================

/// Recursively scan a raw JSON `ReaderPacket` for forbidden spoiler keys and schema invariants.
pub fn validate_reader_packet_hygiene(
    reader_raw: &Value,
) -> Result<ReaderPacket, GymContractError> {
    scan_forbidden_reader_keys(reader_raw, "$")?;
    let packet: ReaderPacket = serde_json::from_value(reader_raw.clone())
        .map_err(|e| GymContractError::SchemaViolation(e.to_string()))?;

    if packet.schema != "gym-reader-packet/1" {
        return Err(GymContractError::SchemaViolation(format!(
            "unexpected reader schema: {}",
            packet.schema
        )));
    }
    if packet.review_version != "gym-review/1" {
        return Err(GymContractError::SchemaViolation(format!(
            "unexpected review_version: {}",
            packet.review_version
        )));
    }
    if packet.reveal_policy.single_item_feedback != "independent_only"
        || packet.reveal_policy.hint_mode != "per_item_1_to_5"
        || packet.reveal_policy.group_review_requires != "all_items_answered_or_explicitly_revealed"
    {
        return Err(GymContractError::SchemaViolation(
            "reader reveal_policy does not match gym/1 defaults".to_owned(),
        ));
    }
    if packet.items.is_empty() || packet.items.len() > 8 {
        return Err(GymContractError::SchemaViolation(format!(
            "reader item count out of bounds: {}",
            packet.items.len()
        )));
    }
    for item in &packet.items {
        if item.hint_count != 5 {
            return Err(GymContractError::SchemaViolation(format!(
                "reader item {} hint_count must be 5, got {}",
                item.item_id, item.hint_count
            )));
        }
        if item.public.domain_task() != packet.domain_task {
            return Err(GymContractError::SchemaViolation(format!(
                "reader item {} task {} != packet domain_task {}",
                item.item_id,
                item.public.domain_task(),
                packet.domain_task
            )));
        }
    }

    Ok(packet)
}

fn scan_forbidden_reader_keys(value: &Value, path: &str) -> Result<(), GymContractError> {
    match value {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                scan_forbidden_reader_keys(item, &format!("{path}[{i}]"))?;
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if FORBIDDEN_READER_KEYS.contains(&lower.as_str()) {
                    return Err(GymContractError::SpoilerKeyForbidden(format!("{path}.{k}")));
                }
                scan_forbidden_reader_keys(v, &format!("{path}.{k}"))?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
    Ok(())
}

/// Validate 5-stage `ReviewManifest` structure, fact_id bindings, and pre-stage-4 anti-jargon gate.
pub fn validate_review_manifest(review: &ReviewManifest) -> Result<(), GymContractError> {
    if review.schema != "gym-review/1" || review.review_version != "gym-review/1" {
        return Err(GymContractError::SchemaViolation(
            "invalid review manifest schema/version".to_owned(),
        ));
    }
    if review.stages.len() != 5 {
        return Err(GymContractError::SchemaViolation(format!(
            "review must have exactly 5 stages, got {}",
            review.stages.len()
        )));
    }

    let fact_ids: BTreeSet<&str> = review.facts.iter().map(|f| f.fact_id.as_str()).collect();
    if fact_ids.len() != review.facts.len() {
        return Err(GymContractError::SchemaViolation(
            "duplicate fact_id in review.facts".to_owned(),
        ));
    }

    let item_ids: BTreeSet<&str> = review.item_ids.iter().map(String::as_str).collect();
    for item_id in &review.item_ids {
        match review.item_hints.get(item_id) {
            Some(hints) if hints.len() == 5 && hints.iter().all(|h| !h.trim().is_empty()) => {}
            _ => {
                return Err(GymContractError::SchemaViolation(format!(
                    "review.item_hints missing 5 non-empty hints for {item_id}"
                )));
            }
        }
    }

    for (idx, stage) in review.stages.iter().enumerate() {
        let expected_index = (idx + 1) as u8;
        if stage.stage_index != expected_index {
            return Err(GymContractError::SchemaViolation(format!(
                "review stage {idx} has stage_index {}, expected {expected_index}",
                stage.stage_index
            )));
        }
        let expected_block_id = format!("stage_{expected_index}");
        if stage.block_id != expected_block_id {
            return Err(GymContractError::SchemaViolation(format!(
                "review stage {expected_index} block_id {} != {expected_block_id}",
                stage.block_id
            )));
        }
        if stage.fact_ids.is_empty() {
            return Err(GymContractError::SchemaViolation(format!(
                "review stage {expected_index} must bind at least one fact_id"
            )));
        }
        for fid in &stage.fact_ids {
            if !fact_ids.contains(fid.as_str()) {
                return Err(GymContractError::SchemaViolation(format!(
                    "review stage {expected_index} references unknown fact_id {fid}"
                )));
            }
        }
        for item in stage
            .affected_item_ids
            .iter()
            .chain(stage.requires_unlocked_items.iter())
        {
            if !item_ids.contains(item.as_str()) {
                return Err(GymContractError::SchemaViolation(format!(
                    "review stage {expected_index} references unknown item_id {item}"
                )));
            }
        }

        // Stages 1..=3 must strictly obey the anti-jargon gate.
        if stage.stage_index <= 3 {
            let combined = format!("{}\n{}", stage.title, stage.text);
            for token in FORBIDDEN_BEFORE_STAGE_4_TOKENS {
                if combined.contains(token) {
                    return Err(GymContractError::PreStage4JargonForbidden {
                        stage: stage.stage_index,
                        matched: (*token).to_owned(),
                    });
                }
            }
        }
    }

    Ok(())
}

/// Verify cryptographic binding between a raw JSON `ReaderPacket` and its `TeacherPacket`.
pub fn verify_packet_pair_binding(
    reader_raw: &Value,
    teacher: &TeacherPacket,
) -> Result<ReaderPacket, GymContractError> {
    let reader = validate_reader_packet_hygiene(reader_raw)?;
    validate_review_manifest(&teacher.review)?;

    if teacher.schema != "gym-teacher-packet/1" {
        return Err(GymContractError::SchemaViolation(format!(
            "unexpected teacher schema: {}",
            teacher.schema
        )));
    }
    if reader.packet_id != teacher.packet_id {
        return Err(GymContractError::SchemaViolation(format!(
            "packet_id mismatch: reader={} teacher={}",
            reader.packet_id, teacher.packet_id
        )));
    }
    if reader.domain_task != teacher.domain_task {
        return Err(GymContractError::SchemaViolation(format!(
            "domain_task mismatch: reader={} teacher={}",
            reader.domain_task, teacher.domain_task
        )));
    }

    let computed_reader_hash = canonical_json_sha256(reader_raw)?;
    if computed_reader_hash != teacher.reader_canonical_sha256 {
        return Err(GymContractError::PinMismatch {
            field: "reader_canonical_sha256",
            expected: teacher.reader_canonical_sha256.to_string(),
            actual: computed_reader_hash.to_string(),
        });
    }

    let reader_ids: Vec<&str> = reader.items.iter().map(|i| i.item_id.as_str()).collect();
    let teacher_ids: Vec<&str> = teacher.items.iter().map(|i| i.item_id.as_str()).collect();
    if reader_ids != teacher_ids {
        return Err(GymContractError::SchemaViolation(format!(
            "item_id sequence mismatch: reader={reader_ids:?} teacher={teacher_ids:?}"
        )));
    }

    for t_item in &teacher.items {
        let cert_val = Value::Object(
            t_item
                .certificate
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        let computed_cert = canonical_json_sha256(&cert_val)?;
        if computed_cert != t_item.certificate_sha256 {
            return Err(GymContractError::PinMismatch {
                field: "certificate_sha256",
                expected: t_item.certificate_sha256.to_string(),
                actual: computed_cert.to_string(),
            });
        }
    }

    Ok(reader)
}
