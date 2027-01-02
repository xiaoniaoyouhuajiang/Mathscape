//! Pure Gate A / Gate B contract types and promotion invariants (`proposal.md` §01, §03).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    digest::ContentHash,
    error::GymContractError,
    types::{FamilyId, GeneratorRef, PacketId},
};

/// Lifecycle state for a Gate A or Gate B decision record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GateDecisionState {
    Pending,
    Approved,
    Rejected,
    Revoked,
}

/// Gate A receipt binding one immutable packet revision to exact verification & build pins.
///
/// Success NEVER transfers automatically to re-parameterized runs; revoking Gate A
/// prevents new distribution while retaining historical records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GateARecord {
    pub receipt_id: String,
    pub packet_id: PacketId,
    pub packet_rev: u64,
    pub reader_digest: ContentHash,
    pub teacher_digest: ContentHash,
    pub unlock_policy_digest: ContentHash,
    pub verifier_sha256: ContentHash,
    pub core_sha256: ContentHash,
    pub policy_version: String,
    pub state: GateDecisionState,
}

/// Required empirical + human review gates before promoting a mother-structure family (Gate B).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GateBEvidenceChecklist {
    pub has_counterexamples: bool,
    pub has_held_out_structure: bool,
    pub has_cross_session_handoff: bool,
    pub has_delayed_user_transfer: bool,
    pub has_human_review: bool,
}

impl GateBEvidenceChecklist {
    /// True only when all 5 mandatory Gate B evidence conditions hold.
    pub const fn is_complete(self) -> bool {
        self.has_counterexamples
            && self.has_held_out_structure
            && self.has_cross_session_handoff
            && self.has_delayed_user_transfer
            && self.has_human_review
    }
}

/// Gate B record binding an immutable family revision and frozen verified member set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GateBRecord {
    pub family_id: FamilyId,
    pub family_rev: u64,
    pub decision_seq: u64,
    pub generator_ref: GeneratorRef,
    pub generator_version: String,
    pub member_reader_digests: Vec<ContentHash>,
    pub gate_a_receipt_ids: Vec<String>,
    pub evidence: GateBEvidenceChecklist,
    pub state: GateDecisionState,
}

/// Validate whether a Gate B promotion is eligible to enter the long-term bank.
///
/// Enforces:
/// - `decision_seq >= 1`
/// - Non-empty frozen member set matching 1-to-1 with supplied Gate A receipts
/// - Every referenced Gate A receipt is currently `Approved` (none `Revoked`/`Rejected`/`Pending`)
/// - All 5 Gate B evidence checks are satisfied
pub fn validate_gate_b_promotion(
    record: &GateBRecord,
    gate_a_records: &[GateARecord],
) -> Result<(), GymContractError> {
    if record.decision_seq == 0 {
        return Err(GymContractError::GateViolation(
            "Gate B decision_seq must start at 1".to_owned(),
        ));
    }
    if record.member_reader_digests.is_empty() {
        return Err(GymContractError::GateViolation(
            "Gate B requires at least one frozen verified member packet".to_owned(),
        ));
    }
    if record.member_reader_digests.len() != record.gate_a_receipt_ids.len() {
        return Err(GymContractError::GateViolation(
            "Gate B member_reader_digests must match gate_a_receipt_ids 1-to-1".to_owned(),
        ));
    }
    if !record.evidence.is_complete() {
        return Err(GymContractError::GateViolation(
            "Gate B requires all 5 evidence gates (counterexamples, held-out structure, cross-session handoff, delayed user transfer, human review)".to_owned(),
        ));
    }

    for (member_digest, receipt_id) in record
        .member_reader_digests
        .iter()
        .zip(record.gate_a_receipt_ids.iter())
    {
        let Some(receipt) = gate_a_records.iter().find(|r| &r.receipt_id == receipt_id) else {
            return Err(GymContractError::GateViolation(format!(
                "missing Gate A receipt {receipt_id} for member {member_digest}"
            )));
        };
        if &receipt.reader_digest != member_digest {
            return Err(GymContractError::GateViolation(format!(
                "Gate A receipt {receipt_id} reader_digest mismatch: expected {member_digest}, got {}",
                receipt.reader_digest
            )));
        }
        if receipt.state != GateDecisionState::Approved {
            return Err(GymContractError::GateViolation(format!(
                "Gate A receipt {receipt_id} is {:?}, not approved",
                receipt.state
            )));
        }
    }

    Ok(())
}
