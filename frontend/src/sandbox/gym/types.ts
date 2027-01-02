/**
 * Closed TypeScript contract types mirroring `crates/mathscape-gym` (`gym/1` + Desktop 2A/2B/2C DTOs).
 *
 * Invariants:
 * - Large unsigned 64-bit seeds (`SeedU64String`) and arbitrary-precision rationals
 *   (`ExactRationalString`) are ALWAYS transported as strings so JS `Number` never loses precision.
 * - Learner-facing types (`ReaderPacket`, `GymPlayView`, `ReaderItemView`, `VisibleBlock`)
 *   structurally omit `TeacherPacket`, certificates, generator names, answer digests, and locked hints.
 */

export type ContentHash = `sha256:${string}`;
export type SeedU64String = string;
export type ExactRationalString = string;
export type ExactRationalWire = number | ExactRationalString;

export type PlayId = string;
export type PacketHandle = string;
export type PacketId = string;
export type ItemId = string;
export type GroupId = string;
export type BlockId = string;
export type FactId = string;
export type RunId = string;
export type BundleId = string;
export type RequestId = string;
export type GeneratorRef = string;

export const DOMAIN_TASKS = [
  "linear_observation/v1",
  "affine_orbit/v1",
  "time_observation/v1",
  "matrix_orbit/v1",
  "duality_farkas/v1",
  "inequality_tightness/v1",
] as const;

export type DomainTask = (typeof DOMAIN_TASKS)[number];

export interface GymProductDefaults {
  readonly single_item_feedback_independent_only: boolean;
  readonly allow_explicit_early_reveal_with_exposure: boolean;
  readonly research_auto_wake_model_default: boolean;
  readonly dynamic_isolation_default_enabled: boolean;
}

export interface GymReleasePin {
  readonly protocol: "gym/1";
  readonly protocol_major: 1;
  readonly core_name: "mathscape-gym-core";
  readonly core_version: string;
  readonly policy_version: string;
  readonly entry: "synthesis.gym.worker";
  readonly core_sha256: ContentHash;
  readonly verifier_sha256: ContentHash;
  readonly schema_sha256: ContentHash;
  readonly file_count: number;
  readonly total_bytes: number;
}

// ============================================================================
// Six-domain `PublicProblem` tagged projections (`DomainInput`)
// ============================================================================

export interface LinearObservationPublic {
  readonly task: "linear_observation/v1";
  readonly field: "Q";
  readonly A: readonly (readonly ExactRationalWire[])[];
  readonly y: readonly ExactRationalWire[];
  readonly c: readonly ExactRationalWire[];
}

export interface AffineOrbitPublic {
  readonly task: "affine_orbit/v1";
  readonly field: "Q";
  readonly L: number;
  readonly M: number;
  readonly B: number;
  readonly initial: number;
  readonly N: number;
}

export interface TimeObservationPublic {
  readonly task: "time_observation/v1";
  readonly field: "Q";
  readonly A: readonly (readonly ExactRationalWire[])[];
  readonly P: readonly (readonly ExactRationalWire[])[];
  readonly y: readonly (readonly ExactRationalWire[])[];
  readonly c: readonly ExactRationalWire[];
}

export type MatrixGoal = "basis" | "metric" | "energy" | "gain";

export interface MatrixOrbitPublic {
  readonly task: "matrix_orbit/v1";
  readonly field: "Q";
  readonly M: readonly (readonly ExactRationalWire[])[];
  readonly goal: MatrixGoal;
  readonly tau?: ExactRationalWire;
  readonly limit?: number;
}

export interface DualityArbitragePublic {
  readonly task: "duality_farkas/v1";
  readonly field: "Q";
  readonly skin: "arbitrage";
  readonly payoffs: readonly (readonly ExactRationalWire[])[];
  readonly prices: readonly ExactRationalWire[];
}

export interface DualityFlowPublic {
  readonly task: "duality_farkas/v1";
  readonly field: "Q";
  readonly skin: "flow";
  readonly n: number;
  readonly source: number;
  readonly sink: number;
  readonly edges: readonly (readonly [number, number, ExactRationalWire])[];
  readonly target: ExactRationalWire;
}

export type DualityFarkasPublic = DualityArbitragePublic | DualityFlowPublic;

export type InequalityDomain = "R" | "R_>=0";
export type InequalityAssumptionKind = "eq" | "ge";
export type InequalityGoal = "decide" | "tightness";

export interface InequalityAssumption {
  readonly kind: InequalityAssumptionKind;
  readonly poly: string;
}

export interface InequalityTightnessPublic {
  readonly task: "inequality_tightness/v1";
  readonly field: "Q";
  readonly vars: readonly string[];
  readonly domain: InequalityDomain;
  readonly assumptions: readonly InequalityAssumption[];
  readonly lhs: string;
  readonly rhs: string;
  readonly goal: InequalityGoal;
}

export type DomainInput =
  | LinearObservationPublic
  | AffineOrbitPublic
  | TimeObservationPublic
  | MatrixOrbitPublic
  | DualityFarkasPublic
  | InequalityTightnessPublic;

// ============================================================================
// Wire `ReaderPacket` & Unlock Policy (`gym-reader-packet/1`)
// ============================================================================

export type PacketOrigin = "builtin" | "experiment";

export interface RevealPolicy {
  readonly single_item_feedback: "independent_only";
  readonly hint_mode: "per_item_1_to_5";
  readonly group_review_requires: "all_items_answered_or_explicitly_revealed";
}

export type UnlockDependencyKind =
  | "single_item_feedback"
  | "progressive_hint"
  | "group_review_stage";

export interface UnlockDependency {
  readonly block_id: BlockId;
  readonly kind: UnlockDependencyKind;
  readonly requires_items: readonly ItemId[];
  readonly affected_item_ids: readonly ItemId[];
  readonly marks_exposed?: boolean;
}

export interface ReaderItem {
  readonly item_id: ItemId;
  readonly prompt_title: string;
  readonly statement: string;
  readonly public: DomainInput;
  readonly answer_format: Readonly<Record<string, unknown>>;
  readonly hint_count: 5;
}

export interface ReaderPacket {
  readonly schema: "gym-reader-packet/1";
  readonly packet_id: PacketId;
  readonly origin: PacketOrigin;
  readonly experimental: boolean;
  readonly group_id: GroupId;
  readonly domain_task: DomainTask;
  readonly review_version: "gym-review/1";
  readonly items: readonly ReaderItem[];
  readonly reveal_policy: RevealPolicy;
  readonly unlock_dependencies: readonly UnlockDependency[];
}

// ============================================================================
// Closed Desktop Tauri Projection DTOs (`proposal.md` §02, §04)
// ============================================================================

export type GymErrorCode =
  | "stale_view"
  | "forbidden"
  | "not_found"
  | "invalid_request"
  | "conflict"
  | "needs_confirmation"
  | "locked"
  | "runtime_unavailable"
  | "capability_missing"
  | "budget_exceeded"
  | "clip_conflict"
  | "isolation_unavailable"
  | "internal";

export interface GymCommandError {
  readonly code: GymErrorCode;
  readonly retryable: boolean;
  readonly request_id?: RequestId;
}

export type AnswerState = "unanswered" | "submitted";
export type ItemVerificationState = "ungraded" | "pending" | "verified" | "unknown";
export type ExposureKind =
  | "early_reveal"
  | "prior_research"
  | "cross_pack_propagated"
  | "unknown";

export interface ItemPlayState {
  readonly answer: AnswerState;
  readonly hint_max: number | null;
  readonly review_max: number;
  readonly verification: ItemVerificationState;
}

export interface GymListPlayableRequest {
  readonly cursor?: string;
  readonly limit?: number;
}

export interface PlayablePackSummary {
  readonly packet_handle: PacketHandle;
  readonly title: string;
  readonly domain_task: DomainTask;
  readonly origin: PacketOrigin;
  readonly experimental: boolean;
  readonly item_count: number;
  readonly prior_exposed: boolean;
  readonly offline_playable: boolean;
}

export interface GymListPlayableResponse {
  readonly packs: readonly PlayablePackSummary[];
  readonly next_cursor?: string;
}

export interface GymOpenPlayRequest {
  readonly packet_handle: PacketHandle;
  readonly request_id: RequestId;
}

export interface GymPlayGetRequest {
  readonly play_id: PlayId;
}

export interface AnswerSpecView {
  readonly kind: string;
  readonly choices: readonly string[];
  readonly accepts_rational_value: boolean;
  readonly accepts_ink_submission: boolean;
}

export interface SubmitInkRef {
  readonly document_id: string;
  readonly page_id: string;
  readonly captured_head_seq: number;
  readonly stroke_ids: readonly string[];
}

export interface ReaderItemView {
  readonly item_id: ItemId;
  readonly prompt_title: string;
  readonly statement: string;
  readonly public: DomainInput;
  readonly answer_spec: AnswerSpecView;
  readonly hint_count: number;
  readonly state: ItemPlayState;
  readonly latest_prediction?: string;
  readonly latest_ink_ref?: SubmitInkRef;
}

export type GymRevealKind = "single_item_feedback" | "hint" | "review_stage";
export type PlayControlState =
  | "available"
  | "requires_early_confirm"
  | "locked"
  | "revealed";

export interface PlayControl {
  readonly block_id: BlockId;
  readonly kind: GymRevealKind;
  readonly item_id?: ItemId;
  readonly level?: number;
  readonly state: PlayControlState;
  readonly affected_item_ids: readonly ItemId[];
}

export interface PriorExposureSummary {
  readonly item_id: ItemId;
  readonly kind: ExposureKind;
}

export type RenderOp =
  | {
      readonly op: "highlight";
      readonly target_id: string;
      readonly fact_id?: FactId;
    }
  | {
      readonly op: "substitute";
      readonly target_id: string;
      readonly fact_id: FactId;
      readonly format_key: string;
    }
  | {
      readonly op: "compare";
      readonly left_item_id: ItemId;
      readonly right_item_id: ItemId;
      readonly fact_ids: readonly FactId[];
    }
  | {
      readonly op: "advance";
      readonly stage_index: number;
      readonly label_key: string;
    }
  | {
      readonly op: "annotate";
      readonly target_id: string;
      readonly fact_id?: FactId;
      readonly text_key: string;
      readonly verified_text?: string;
    };

export interface VisibleBlock {
  readonly block_id: BlockId;
  readonly kind: GymRevealKind;
  readonly level?: number;
  readonly affected_item_ids: readonly ItemId[];
  readonly title?: string;
  readonly text?: string;
  readonly ops: readonly RenderOp[];
}

export interface GymPlayView {
  readonly play_id: PlayId;
  readonly packet_handle: PacketHandle;
  readonly rev: number;
  readonly domain_task: DomainTask;
  readonly title: string;
  readonly experimental: boolean;
  readonly items: readonly ReaderItemView[];
  readonly revealed_blocks: readonly VisibleBlock[];
  readonly controls: readonly PlayControl[];
  readonly prior_exposure: readonly PriorExposureSummary[];
  readonly closed_ms?: number;
}

export type VerificationStatus = "verified" | "unknown" | "unsupported" | "invalid_input";
export type PredictionVerdict = "correct" | "incorrect" | "unknown" | "not_provided";
export type WitnessVerdict = "accepted" | "rejected" | "unknown" | "not_provided";

export interface LearnerJudgeProjection {
  readonly status: VerificationStatus;
  readonly prediction_verdict: PredictionVerdict;
  readonly witness_verdict: WitnessVerdict;
  readonly scope: string | null;
  readonly reason_code: string | null;
}

export interface GymSubmitAnswerRequest {
  readonly play_id: PlayId;
  readonly item_id: ItemId;
  readonly expected_rev: number;
  readonly request_id: RequestId;
  readonly prediction?: string;
  readonly ink_ref?: SubmitInkRef;
}

export type SubmitVerificationStatus =
  | "saved_offline_unverified"
  | "pending_runtime"
  | "verified_independent"
  | "deferred_until_group_ready"
  | "unknown";

export interface GymSubmitAnswerResponse {
  readonly play_id: PlayId;
  readonly item_id: ItemId;
  readonly rev: number;
  readonly saved: boolean;
  readonly verification: SubmitVerificationStatus;
  readonly independent_judge?: LearnerJudgeProjection;
  readonly controls: readonly PlayControl[];
}

export interface GymRevealRequest {
  readonly play_id: PlayId;
  readonly item_id?: ItemId;
  readonly expected_rev: number;
  readonly request_id: RequestId;
  readonly kind: GymRevealKind;
  readonly level?: number;
  readonly confirm_early: boolean;
}

export type GymRevealResponse =
  | {
      readonly outcome: "revealed";
      readonly rev: number;
      readonly block: VisibleBlock;
      readonly controls: readonly PlayControl[];
    }
  | {
      readonly outcome: "needs_confirmation";
      readonly rev: number;
      readonly block_id: BlockId;
      readonly affected_item_ids: readonly ItemId[];
      readonly unsubmitted_items: readonly ItemId[];
    }
  | {
      readonly outcome: "locked";
      readonly rev: number;
      readonly block_id: BlockId;
      readonly missing_submitted: readonly ItemId[];
      readonly missing_blocks: readonly BlockId[];
    };

export interface GymClosePlayRequest {
  readonly play_id: PlayId;
  readonly expected_rev: number;
  readonly request_id: RequestId;
}

export interface GymClosePlayResponse {
  readonly play_id: PlayId;
  readonly closed_ms: number;
  readonly rev: number;
}

export type GymRunState =
  | "queued"
  | "running"
  | "cancel_requested"
  | "cancelled"
  | "interrupted"
  | "succeeded"
  | "failed";

export interface GymRunEvent {
  readonly instance_epoch: number;
  readonly run_id: RunId;
  readonly seq: number;
  readonly state: GymRunState;
  readonly attempted: number;
  readonly accepted: number;
  readonly reason_code?: string;
}
