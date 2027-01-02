//! Closed Desktop Tauri projection DTOs for 2A/2B/2C (`proposal.md` §02, §04).
//!
//! Design invariants:
//! - All fields use `snake_case`, closed structs/enums (`#[serde(deny_unknown_fields)]`).
//! - These types are Desktop UI projections, NEVER raw copies of `TeacherPacket` or `gym/1`
//!   certificates.
//! - `ReaderItemView` / `GymPlayView` / `VisibleBlock` NEVER carry certificates, generator names,
//!   reference answer digests, or locked sibling answers.
//! - `RenderOp` is strictly limited to 5 declarative operations (`highlight`, `substitute`,
//!   `compare`, `advance`, `annotate`); NO HTML, JS, URLs, file paths, or expression eval.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    types::{BlockId, DomainTask, FactId, ItemId, PacketHandle, PlayId, RequestId, RunId},
    unlock::{ExposureKind, ItemPlayState},
    wire::{DomainInput, LearnerJudgeProjection, PacketOrigin},
};

/// Closed cross-command Desktop error codes (`proposal.md` §02).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GymErrorCode {
    StaleView,
    Forbidden,
    NotFound,
    InvalidRequest,
    Conflict,
    NeedsConfirmation,
    Locked,
    RuntimeUnavailable,
    CapabilityMissing,
    BudgetExceeded,
    ClipConflict,
    IsolationUnavailable,
    Internal,
}

/// Sanitized cross-command Tauri error DTO (never carries proofs, internal paths, or raw exceptions).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymCommandError {
    pub code: GymErrorCode,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<RequestId>,
}

/// Request for `gym_list_playable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymListPlayableRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Maximum 40 per page (`proposal.md` §02).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u8>,
}

/// Neutral learner-facing summary of one playable pack (zero research/conclusion labels).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayablePackSummary {
    pub packet_handle: PacketHandle,
    pub title: String,
    pub domain_task: DomainTask,
    pub origin: PacketOrigin,
    pub experimental: bool,
    pub item_count: u8,
    pub prior_exposed: bool,
    pub offline_playable: bool,
}

/// Response for `gym_list_playable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymListPlayableResponse {
    pub packs: Vec<PlayablePackSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Request for `gym_open_play`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymOpenPlayRequest {
    pub packet_handle: PacketHandle,
    pub request_id: RequestId,
}

/// Request for `gym_play_get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymPlayGetRequest {
    pub play_id: PlayId,
}

/// Neutral answer input schema description for UI widgets (no answer key or target label).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnswerSpecView {
    pub kind: String,
    #[serde(default)]
    pub choices: Vec<String>,
    pub accepts_rational_value: bool,
    pub accepts_ink_submission: bool,
}

/// Learner-facing projection of one item inside an active play session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaderItemView {
    pub item_id: ItemId,
    pub prompt_title: String,
    pub statement: String,
    pub public: DomainInput,
    pub answer_spec: AnswerSpecView,
    pub hint_count: u8,
    pub state: ItemPlayState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_prediction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_ink_ref: Option<SubmitInkRef>,
}

/// Actionable control projected by the host for the current play revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayControl {
    pub block_id: BlockId,
    pub kind: GymRevealKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    pub state: PlayControlState,
    pub affected_item_ids: Vec<ItemId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayControlState {
    Available,
    RequiresEarlyConfirm,
    Locked,
    Revealed,
}

/// Summary of prior exposures inherited when opening a play session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PriorExposureSummary {
    pub item_id: ItemId,
    pub kind: ExposureKind,
}

/// Closed declarative render operation allowed in the 5-step review player (`proposal.md` §02).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RenderOp {
    Highlight {
        target_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fact_id: Option<FactId>,
    },
    Substitute {
        target_id: String,
        fact_id: FactId,
        format_key: String,
    },
    Compare {
        left_item_id: ItemId,
        right_item_id: ItemId,
        fact_ids: Vec<FactId>,
    },
    Advance {
        stage_index: u8,
        label_key: String,
    },
    Annotate {
        target_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fact_id: Option<FactId>,
        text_key: String,
        #[serde(default)]
        verified_text: Option<String>,
    },
}

/// One already-revealed block projected safely to the Learner UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleBlock {
    pub block_id: BlockId,
    pub kind: GymRevealKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    pub affected_item_ids: Vec<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub ops: Vec<RenderOp>,
}

/// Full safe snapshot returned by `gym_open_play` and `gym_play_get`.
/// Never contains locked blocks, teacher certificates, or sibling spoilers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymPlayView {
    pub play_id: PlayId,
    pub packet_handle: PacketHandle,
    pub rev: u64,
    pub domain_task: DomainTask,
    pub title: String,
    pub experimental: bool,
    pub items: Vec<ReaderItemView>,
    pub revealed_blocks: Vec<VisibleBlock>,
    pub controls: Vec<PlayControl>,
    pub prior_exposure: Vec<PriorExposureSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_ms: Option<i64>,
}

/// Immutable ink selection reference submitted by the learner as a work attempt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubmitInkRef {
    pub document_id: String,
    pub page_id: String,
    pub captured_head_seq: u64,
    pub stroke_ids: Vec<String>,
}

/// Request for `gym_submit_answer` (at least one of `prediction` or `ink_ref` must be present).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymSubmitAnswerRequest {
    pub play_id: PlayId,
    pub item_id: ItemId,
    pub expected_rev: u64,
    pub request_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prediction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_ref: Option<SubmitInkRef>,
}

impl GymSubmitAnswerRequest {
    /// Enforce that at least one of `prediction` or `ink_ref` is supplied.
    pub fn has_attempt(&self) -> bool {
        self.prediction
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || self
                .ink_ref
                .as_ref()
                .is_some_and(|r| !r.stroke_ids.is_empty())
    }
}

/// Safe verification summary returned immediately on answer submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubmitVerificationStatus {
    SavedOfflineUnverified,
    PendingRuntime,
    VerifiedIndependent,
    DeferredUntilGroupReady,
    Unknown,
}

/// Response for `gym_submit_answer`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymSubmitAnswerResponse {
    pub play_id: PlayId,
    pub item_id: ItemId,
    pub rev: u64,
    pub saved: bool,
    pub verification: SubmitVerificationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub independent_judge: Option<LearnerJudgeProjection>,
    pub controls: Vec<PlayControl>,
}

/// Kind of teaching block requested via `gym_reveal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GymRevealKind {
    SingleItemFeedback,
    Hint,
    ReviewStage,
}

/// Request for `gym_reveal`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymRevealRequest {
    pub play_id: PlayId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<ItemId>,
    pub expected_rev: u64,
    pub request_id: RequestId,
    pub kind: GymRevealKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    pub confirm_early: bool,
}

/// Outcome returned by `gym_reveal`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum GymRevealResponse {
    Revealed {
        rev: u64,
        block: VisibleBlock,
        controls: Vec<PlayControl>,
    },
    NeedsConfirmation {
        rev: u64,
        block_id: BlockId,
        affected_item_ids: Vec<ItemId>,
        unsubmitted_items: Vec<ItemId>,
    },
    Locked {
        rev: u64,
        block_id: BlockId,
        missing_submitted: Vec<ItemId>,
        missing_blocks: Vec<BlockId>,
    },
}

/// Request for `gym_close_play`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymClosePlayRequest {
    pub play_id: PlayId,
    pub expected_rev: u64,
    pub request_id: RequestId,
}

/// Response for `gym_close_play`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymClosePlayResponse {
    pub play_id: PlayId,
    pub closed_ms: i64,
    pub rev: u64,
}

/// Asynchronous `gym://run` event payload delivered only to research windows (`proposal.md` §04).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymRunEvent {
    pub instance_epoch: u64,
    pub run_id: RunId,
    pub seq: u64,
    pub state: GymRunState,
    pub attempted: u64,
    pub accepted: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

/// Closed lifecycle state of an asynchronous gym experiment run (`proposal.md` §03).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GymRunState {
    Queued,
    Running,
    CancelRequested,
    Cancelled,
    Interrupted,
    Succeeded,
    Failed,
}
