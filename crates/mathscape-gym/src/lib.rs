//! Pure Rust protocol, pin, unlock, Desktop projection, and Gate A/B contract crate for Mathscape `gym`.
//!
//! Intentionally depends on NO Tauri runtime, NO SQLite (`rusqlite`), and NO Python subprocesses.
//! Serves as the single Rust source of truth consumed by:
//! - `mathscape-tool-gym` (2B resident worker & core pin verification)
//! - `mathscape-store-sqlite` (2B storage & Gate A/B persistence)
//! - `mathscape-desktop` (2A/2B/2C commands, unlock enforcement, and projections)
//! - `frontend/src/sandbox/gym/` (mirrored closed TypeScript DTOs & shared `fixtures/gym/` tests)

pub mod desktop_dto;
pub mod digest;
pub mod error;
pub mod gate;
pub mod pin;
pub mod types;
pub mod unlock;
pub mod wire;

pub use desktop_dto::{
    AnswerSpecView, GymClosePlayRequest, GymClosePlayResponse, GymCommandError, GymErrorCode,
    GymListPlayableRequest, GymListPlayableResponse, GymOpenPlayRequest, GymPlayGetRequest,
    GymPlayView, GymRevealKind, GymRevealRequest, GymRevealResponse, GymRunEvent, GymRunState,
    GymSubmitAnswerRequest, GymSubmitAnswerResponse, PlayControl, PlayControlState,
    PlayablePackSummary, PriorExposureSummary, ReaderItemView, RenderOp, SubmitInkRef,
    SubmitVerificationStatus, VisibleBlock,
};
pub use digest::{
    ContentHash, FORBIDDEN_CODE_KEYS, Pinned, canonical_json_bytes, canonical_json_sha256,
    parse_strict_json, reject_code_keys, reject_floats, sha256_raw_bytes,
};
pub use error::GymContractError;
pub use gate::{
    GateARecord, GateBEvidenceChecklist, GateBRecord, GateDecisionState, validate_gate_b_promotion,
};
pub use pin::{
    CoreTreeCheckOptions, DISTRIBUTION_JSON_BYTES, DistributionFileEntry, DistributionManifest,
    GYM_CORE_NAME, GYM_CORE_VERSION, GYM_POLICY_VERSION, GYM_PROTOCOL_MAJOR, GYM_PROTOCOL_VERSION,
    GYM_SCHEMA_REL_PATH, GYM_V1_SCHEMA_BYTES, GYM_WORKER_ENTRY, GymReleasePin,
    PINNED_CORE_FILE_COUNT, PINNED_CORE_SHA256, PINNED_CORE_TOTAL_BYTES, PINNED_SCHEMA_SHA256,
    PINNED_VERIFIER_SHA256, pinned_release, validate_manifest_against_pin, verify_core_tree,
    verify_core_tree_with_options, verify_embedded_pins,
};
pub use types::{
    APPROVED_PRODUCT_DEFAULTS, BlockId, BundleId, DomainTask, ExactRational, FactId, FamilyId,
    GeneratorRef, GroupId, GymProductDefaults, ItemId, PacketHandle, PacketId, PlayId, RequestId,
    RunId, ScopeId, SeedU64, StageId,
};
pub use unlock::{
    AnswerState, ExposureEvent, ExposureKind, ItemPlayState, ItemVerificationState, RevealDecision,
    UnlockBlockSpec, evaluate_reveal, validate_unlock_graph,
};
pub use wire::{
    AffineOrbitPublic, BackendKind, CandidateGroup, CandidateItem, DomainDescriptor, DomainInput,
    DualityFarkasPublic, FORBIDDEN_BEFORE_STAGE_4_TOKENS, FORBIDDEN_READER_KEYS, FactEntry,
    GateACheck, GeneratorKind, GeneratorManifest, GymErrorChannel, GymMethod, HelloParams,
    HelloResult, InequalityAssumption, InequalityAssumptionKind, InequalityDomain, InequalityGoal,
    InequalityTightnessPublic, JsonRpcErrorData, JsonRpcErrorObject, JsonRpcErrorResponse,
    JsonRpcRequest, JsonRpcResponse, JsonRpcSuccessResponse, JudgeParams, JudgeResult,
    LearnerJudgeProjection, LinearObservationPublic, MatrixGoal, MatrixOrbitPublic, PacketOrigin,
    PredictionVerdict, ReaderItem, ReaderPacket, ReproLevel, RevealPolicy, ReviewManifest,
    ReviewStage, RuntimeCapabilities, RuntimeManifest, SampleParams, SampleResult, SolveLimits,
    SolveParams, TeacherItem, TeacherPacket, TimeObservationPublic, UnlockDependency,
    UnlockDependencyKind, VerificationResult, VerificationStatus, VerifyParams, VerifyResult,
    VerifyVerdict, WireLimits, WitnessVerdict, classify_rpc_error, validate_reader_packet_hygiene,
    validate_review_manifest, verify_packet_pair_binding,
};
