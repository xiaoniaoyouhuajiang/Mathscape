//! Participatory working claims (`docs/proposals/participatory-subgraph-v0.1.md` §4).
//!
//! Working claims are strictly learner-side drafting records bound to an
//! `inquiry_id`. They never mutate `map_objects` or `proposed_change_sets`.
//! At most one claim per inquiry may have `is_active = true` (enforced by a
//! unique partial index in SQLite and transactional demotion on activation).

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{SqliteArtifactStore, SqliteStoreError, inquiries::invariant};

pub const WORKING_CLAIM_PREFIX: &str = "mathscape:working-claim/";
pub const MAX_USER_CLAIM_CHARS: usize = 2_000;
pub const MAX_MIRROR_CHARS: usize = 1_200;
pub const MAX_PROBE_CHARS: usize = 1_200;
pub const MAX_GAP_CHARS: usize = 1_200;
pub const MAX_EVIDENCE_REF_CHARS: usize = 512;
pub const MAX_HISTORY_EVENTS: usize = 40;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingClaimStatus {
    Sketching,
    Probing,
    AgreedGap,
    Converged,
    Archived,
    Promoted,
}

impl WorkingClaimStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sketching => "sketching",
            Self::Probing => "probing",
            Self::AgreedGap => "agreed_gap",
            Self::Converged => "converged",
            Self::Archived => "archived",
            Self::Promoted => "promoted",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "sketching" => Ok(Self::Sketching),
            "probing" => Ok(Self::Probing),
            "agreed_gap" => Ok(Self::AgreedGap),
            "converged" => Ok(Self::Converged),
            "archived" => Ok(Self::Archived),
            "promoted" => Ok(Self::Promoted),
            other => Err(SqliteStoreError::InvalidStoredValue {
                field: "working_claims.status",
                value: other.to_owned(),
            }),
        }
    }

    pub fn can_be_active(self) -> bool {
        matches!(
            self,
            Self::Sketching | Self::Probing | Self::AgreedGap | Self::Converged
        )
    }

    pub fn agent_writable(self) -> bool {
        matches!(
            self,
            Self::Sketching | Self::Probing | Self::AgreedGap | Self::Converged
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkingClaimInkRef {
    pub snapshot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkingClaimEvent {
    pub at: String,
    pub actor: String,
    pub action: String,
    pub summary: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkingClaim {
    pub claim_id: String,
    pub inquiry_id: String,
    pub status: WorkingClaimStatus,
    pub is_active: bool,
    pub user_claim: String,
    pub agent_mirror: Option<String>,
    pub active_probe: Option<String>,
    pub probe_evidence_ref: Option<String>,
    pub gap_note: Option<String>,
    pub ink_ref: Option<WorkingClaimInkRef>,
    pub history: Vec<WorkingClaimEvent>,
    pub promoted_change_set_id: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Patch input for creating or updating a working claim (used by MCP `claim.upsert`).
#[derive(Clone, Debug)]
pub struct UpsertWorkingClaimInput {
    pub claim_id: Option<String>,
    pub inquiry_id: String,
    pub status: WorkingClaimStatus,
    pub user_claim: Option<String>,
    pub agent_mirror: Option<Option<String>>,
    pub active_probe: Option<Option<String>>,
    pub probe_evidence_ref: Option<Option<String>>,
    pub gap_note: Option<Option<String>>,
    pub ink_ref: Option<Option<WorkingClaimInkRef>>,
    pub actor: String,
    pub action: String,
    pub summary: Option<String>,
    pub make_active: bool,
}

/// Explicit learner-side UI actions on a working claim.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UserWorkingClaimAction {
    /// Start a new claim manually under `inquiry_id` and focus it.
    Create {
        inquiry_id: String,
        user_claim: String,
        #[serde(default)]
        ink_ref: Option<WorkingClaimInkRef>,
    },
    /// Learner corrects 小π's mirror paraphrase or revises their own claim.
    CorrectMirror {
        claim_id: String,
        user_claim: String,
        #[serde(default)]
        note: Option<String>,
    },
    /// Learner explicitly marks `?` / deferred gap to keep as Debt.
    MarkGap { claim_id: String, gap_note: String },
    /// Learner parks the claim ("暂存收起 / 只留在本问题"); never writes to the map.
    Park { claim_id: String },
    /// Learner brings a parked/historical claim back as the single active focus.
    Resume { claim_id: String },
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), SqliteStoreError> {
    db.prepare(
        "SELECT claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                promoted_change_set_id, revision, created_at, updated_at
         FROM working_claims LIMIT 0",
    )?;
    Ok(())
}

fn clean_text(
    raw: &str,
    max_chars: usize,
    field: &'static str,
) -> Result<String, SqliteStoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invariant(format!("{field} must not be blank")));
    }
    if trimmed.chars().count() > max_chars {
        return Err(invariant(format!(
            "{field} exceeds maximum length of {max_chars} characters"
        )));
    }
    Ok(trimmed.to_owned())
}

fn clean_optional_text(
    raw: Option<String>,
    max_chars: usize,
    field: &'static str,
) -> Result<Option<String>, SqliteStoreError> {
    match raw {
        None => Ok(None),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > max_chars {
                return Err(invariant(format!(
                    "{field} exceeds maximum length of {max_chars} characters"
                )));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

fn validate_ink_ref(ink_ref: &WorkingClaimInkRef) -> Result<WorkingClaimInkRef, SqliteStoreError> {
    let snapshot_id = clean_text(&ink_ref.snapshot_id, 256, "ink_ref.snapshot_id")?;
    if snapshot_id.chars().any(char::is_control) {
        return Err(invariant("ink_ref.snapshot_id contains control characters"));
    }
    let label = clean_optional_text(ink_ref.label.clone(), 200, "ink_ref.label")?;
    Ok(WorkingClaimInkRef {
        snapshot_id,
        page_index: ink_ref.page_index,
        label,
    })
}

fn row_to_claim(row: &rusqlite::Row<'_>) -> Result<WorkingClaim, SqliteStoreError> {
    let status_raw: String = row.get(2)?;
    let is_active_int: i64 = row.get(3)?;
    let ink_json: Option<String> = row.get(9)?;
    let history_json: String = row.get(10)?;
    Ok(WorkingClaim {
        claim_id: row.get(0)?,
        inquiry_id: row.get(1)?,
        status: WorkingClaimStatus::parse(&status_raw)?,
        is_active: is_active_int != 0,
        user_claim: row.get(4)?,
        agent_mirror: row.get(5)?,
        active_probe: row.get(6)?,
        probe_evidence_ref: row.get(7)?,
        gap_note: row.get(8)?,
        ink_ref: match ink_json {
            Some(raw) => Some(serde_json::from_str(&raw)?),
            None => None,
        },
        history: serde_json::from_str(&history_json)?,
        promoted_change_set_id: row.get(11)?,
        revision: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn new_claim_id(inquiry_id: &str, user_claim: &str, now: &str, salt: u64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(inquiry_id.as_bytes());
    hasher.update([0]);
    hasher.update(user_claim.as_bytes());
    hasher.update([0]);
    hasher.update(now.as_bytes());
    hasher.update([0]);
    hasher.update(salt.to_le_bytes());
    let hex: String = hasher
        .finalize()
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{WORKING_CLAIM_PREFIX}{hex}")
}

fn push_event(history: &mut Vec<WorkingClaimEvent>, event: WorkingClaimEvent) {
    history.push(event);
    if history.len() > MAX_HISTORY_EVENTS {
        let drop_count = history.len() - MAX_HISTORY_EVENTS;
        history.drain(0..drop_count);
    }
}

fn fetch_claim_tx(
    tx: &rusqlite::Transaction<'_>,
    claim_id: &str,
) -> Result<Option<WorkingClaim>, SqliteStoreError> {
    tx.query_row(
        "SELECT claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                promoted_change_set_id, revision, created_at, updated_at
         FROM working_claims
         WHERE claim_id = ?1",
        [claim_id],
        |row| Ok(row_to_claim(row)),
    )
    .optional()?
    .transpose()
}

fn ensure_inquiry_exists(
    tx: &rusqlite::Transaction<'_>,
    inquiry_id: &str,
) -> Result<(), SqliteStoreError> {
    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM inquiries WHERE inquiry_id = ?1",
            [inquiry_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(invariant(format!("unknown_inquiry: {inquiry_id}")));
    }
    Ok(())
}

impl SqliteArtifactStore {
    pub fn list_working_claims(
        &self,
        inquiry_id: &str,
    ) -> Result<Vec<WorkingClaim>, SqliteStoreError> {
        let mut stmt = self.connection.prepare(
            "SELECT claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                    active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                    promoted_change_set_id, revision, created_at, updated_at
             FROM working_claims
             WHERE inquiry_id = ?1
             ORDER BY is_active DESC, updated_at DESC, rowid DESC",
        )?;
        let mut rows = stmt.query([inquiry_id])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row_to_claim(row)?);
        }
        Ok(out)
    }

    pub fn active_working_claim(
        &self,
        inquiry_id: &str,
    ) -> Result<Option<WorkingClaim>, SqliteStoreError> {
        self.connection
            .query_row(
                "SELECT claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                        active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                        promoted_change_set_id, revision, created_at, updated_at
                 FROM working_claims
                 WHERE inquiry_id = ?1 AND is_active = 1
                 LIMIT 1",
                [inquiry_id],
                |row| Ok(row_to_claim(row)),
            )
            .optional()?
            .transpose()
    }

    pub fn get_working_claim(
        &self,
        claim_id: &str,
    ) -> Result<Option<WorkingClaim>, SqliteStoreError> {
        self.connection
            .query_row(
                "SELECT claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                        active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                        promoted_change_set_id, revision, created_at, updated_at
                 FROM working_claims
                 WHERE claim_id = ?1",
                [claim_id],
                |row| Ok(row_to_claim(row)),
            )
            .optional()?
            .transpose()
    }

    pub fn upsert_working_claim(
        &mut self,
        input: &UpsertWorkingClaimInput,
    ) -> Result<WorkingClaim, SqliteStoreError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        ensure_inquiry_exists(&tx, &input.inquiry_id)?;

        let existing = match input.claim_id.as_deref() {
            Some(id) => {
                let found = fetch_claim_tx(&tx, id)?
                    .ok_or_else(|| invariant(format!("unknown_working_claim: {id}")))?;
                if found.inquiry_id != input.inquiry_id {
                    return Err(invariant(
                        "working_claim inquiry_id does not match existing claim",
                    ));
                }
                if found.status == WorkingClaimStatus::Promoted {
                    return Err(invariant("cannot modify an already promoted working claim"));
                }
                Some(found)
            }
            None => None,
        };

        let user_claim = match (&existing, &input.user_claim) {
            (_, Some(text)) => clean_text(text, MAX_USER_CLAIM_CHARS, "user_claim")?,
            (Some(old), None) => old.user_claim.clone(),
            (None, None) => {
                return Err(invariant("user_claim is required when creating a claim"));
            }
        };
        let agent_mirror = match (&existing, &input.agent_mirror) {
            (_, Some(v)) => clean_optional_text(v.clone(), MAX_MIRROR_CHARS, "agent_mirror")?,
            (Some(old), None) => old.agent_mirror.clone(),
            (None, None) => None,
        };
        let mut active_probe = match (&existing, &input.active_probe) {
            (_, Some(v)) => clean_optional_text(v.clone(), MAX_PROBE_CHARS, "active_probe")?,
            (Some(old), None) => old.active_probe.clone(),
            (None, None) => None,
        };
        let probe_evidence_ref = match (&existing, &input.probe_evidence_ref) {
            (_, Some(v)) => {
                clean_optional_text(v.clone(), MAX_EVIDENCE_REF_CHARS, "probe_evidence_ref")?
            }
            (Some(old), None) => old.probe_evidence_ref.clone(),
            (None, None) => None,
        };
        let gap_note = match (&existing, &input.gap_note) {
            (_, Some(v)) => clean_optional_text(v.clone(), MAX_GAP_CHARS, "gap_note")?,
            (Some(old), None) => old.gap_note.clone(),
            (None, None) => None,
        };
        let ink_ref = match (&existing, &input.ink_ref) {
            (_, Some(Some(r))) => Some(validate_ink_ref(r)?),
            (_, Some(None)) => None,
            (Some(old), None) => old.ink_ref.clone(),
            (None, None) => None,
        };

        if input.status == WorkingClaimStatus::Probing && active_probe.is_none() {
            return Err(invariant(
                "active_probe is required when status is 'probing'",
            ));
        }
        if input.status == WorkingClaimStatus::AgreedGap && gap_note.is_none() {
            return Err(invariant(
                "gap_note is required when status is 'agreed_gap'",
            ));
        }
        if input.status == WorkingClaimStatus::Converged {
            active_probe = None;
        }

        let is_active = input.make_active && input.status.can_be_active();
        if is_active {
            tx.execute(
                "UPDATE working_claims SET is_active = 0 WHERE inquiry_id = ?1 AND is_active = 1",
                [&input.inquiry_id],
            )?;
        }

        let summary = input
            .summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("status -> {}", input.status.as_str()));

        let claim = if let Some(mut old) = existing {
            old.status = input.status;
            old.is_active = is_active;
            old.user_claim = user_claim;
            old.agent_mirror = agent_mirror;
            old.active_probe = active_probe;
            old.probe_evidence_ref = probe_evidence_ref;
            old.gap_note = gap_note;
            old.ink_ref = ink_ref;
            push_event(
                &mut old.history,
                WorkingClaimEvent {
                    at: now.clone(),
                    actor: input.actor.clone(),
                    action: input.action.clone(),
                    summary,
                },
            );
            old.revision += 1;
            old.updated_at = now;
            let ink_json = old
                .ink_ref
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            let history_json = serde_json::to_string(&old.history)?;
            tx.execute(
                "UPDATE working_claims
                 SET status = ?2, is_active = ?3, user_claim = ?4, agent_mirror = ?5,
                     active_probe = ?6, probe_evidence_ref = ?7, gap_note = ?8,
                     ink_ref_json = ?9, history_json = ?10, revision = ?11, updated_at = ?12
                 WHERE claim_id = ?1",
                params![
                    old.claim_id,
                    old.status.as_str(),
                    i64::from(old.is_active),
                    old.user_claim,
                    old.agent_mirror,
                    old.active_probe,
                    old.probe_evidence_ref,
                    old.gap_note,
                    ink_json,
                    history_json,
                    old.revision,
                    old.updated_at,
                ],
            )?;
            old
        } else {
            let count: i64 =
                tx.query_row("SELECT COUNT(*) FROM working_claims", [], |r| r.get(0))?;
            let mut claim_id = new_claim_id(&input.inquiry_id, &user_claim, &now, count as u64);
            let mut salt = count as u64 + 1;
            while fetch_claim_tx(&tx, &claim_id)?.is_some() {
                claim_id = new_claim_id(&input.inquiry_id, &user_claim, &now, salt);
                salt += 1;
            }
            let history = vec![WorkingClaimEvent {
                at: now.clone(),
                actor: input.actor.clone(),
                action: input.action.clone(),
                summary,
            }];
            let claim = WorkingClaim {
                claim_id,
                inquiry_id: input.inquiry_id.clone(),
                status: input.status,
                is_active,
                user_claim,
                agent_mirror,
                active_probe,
                probe_evidence_ref,
                gap_note,
                ink_ref,
                history,
                promoted_change_set_id: None,
                revision: 1,
                created_at: now.clone(),
                updated_at: now,
            };
            let ink_json = claim
                .ink_ref
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            let history_json = serde_json::to_string(&claim.history)?;
            tx.execute(
                "INSERT INTO working_claims (
                    claim_id, inquiry_id, status, is_active, user_claim, agent_mirror,
                    active_probe, probe_evidence_ref, gap_note, ink_ref_json, history_json,
                    promoted_change_set_id, revision, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    claim.claim_id,
                    claim.inquiry_id,
                    claim.status.as_str(),
                    i64::from(claim.is_active),
                    claim.user_claim,
                    claim.agent_mirror,
                    claim.active_probe,
                    claim.probe_evidence_ref,
                    claim.gap_note,
                    ink_json,
                    history_json,
                    claim.promoted_change_set_id,
                    claim.revision,
                    claim.created_at,
                    claim.updated_at,
                ],
            )?;
            claim
        };

        tx.commit()?;
        Ok(claim)
    }

    pub fn apply_user_working_claim_action(
        &mut self,
        action: UserWorkingClaimAction,
    ) -> Result<WorkingClaim, SqliteStoreError> {
        match action {
            UserWorkingClaimAction::Create {
                inquiry_id,
                user_claim,
                ink_ref,
            } => self.upsert_working_claim(&UpsertWorkingClaimInput {
                claim_id: None,
                inquiry_id,
                status: WorkingClaimStatus::Sketching,
                user_claim: Some(user_claim),
                agent_mirror: None,
                active_probe: None,
                probe_evidence_ref: None,
                gap_note: None,
                ink_ref: Some(ink_ref),
                actor: "user".into(),
                action: "user_created".into(),
                summary: Some("用户起草待梳理主张".into()),
                make_active: true,
            }),
            UserWorkingClaimAction::CorrectMirror {
                claim_id,
                user_claim,
                note,
            } => {
                let existing = self
                    .get_working_claim(&claim_id)?
                    .ok_or_else(|| invariant(format!("unknown_working_claim: {claim_id}")))?;
                let summary = note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("用户纠正镜像：{n}"))
                    .unwrap_or_else(|| "用户纠正了小π的镜像复述".into());
                self.upsert_working_claim(&UpsertWorkingClaimInput {
                    claim_id: Some(claim_id),
                    inquiry_id: existing.inquiry_id,
                    status: WorkingClaimStatus::Sketching,
                    user_claim: Some(user_claim),
                    agent_mirror: Some(None),
                    active_probe: Some(None),
                    probe_evidence_ref: Some(None),
                    gap_note: None,
                    ink_ref: None,
                    actor: "user".into(),
                    action: "user_corrected_mirror".into(),
                    summary: Some(summary),
                    make_active: true,
                })
            }
            UserWorkingClaimAction::MarkGap { claim_id, gap_note } => {
                let existing = self
                    .get_working_claim(&claim_id)?
                    .ok_or_else(|| invariant(format!("unknown_working_claim: {claim_id}")))?;
                let clean_gap = clean_text(&gap_note, MAX_GAP_CHARS, "gap_note")?;
                self.upsert_working_claim(&UpsertWorkingClaimInput {
                    claim_id: Some(claim_id),
                    inquiry_id: existing.inquiry_id,
                    status: WorkingClaimStatus::AgreedGap,
                    user_claim: None,
                    agent_mirror: None,
                    active_probe: Some(None),
                    probe_evidence_ref: None,
                    gap_note: Some(Some(clean_gap.clone())),
                    ink_ref: None,
                    actor: "user".into(),
                    action: "user_marked_gap".into(),
                    summary: Some(format!("用户标为存疑（?）：{clean_gap}")),
                    make_active: true,
                })
            }
            UserWorkingClaimAction::Park { claim_id } => {
                let existing = self
                    .get_working_claim(&claim_id)?
                    .ok_or_else(|| invariant(format!("unknown_working_claim: {claim_id}")))?;
                self.upsert_working_claim(&UpsertWorkingClaimInput {
                    claim_id: Some(claim_id),
                    inquiry_id: existing.inquiry_id,
                    status: WorkingClaimStatus::Archived,
                    user_claim: None,
                    agent_mirror: None,
                    active_probe: None,
                    probe_evidence_ref: None,
                    gap_note: None,
                    ink_ref: None,
                    actor: "user".into(),
                    action: "user_parked".into(),
                    summary: Some("用户暂存收起（只留在本问题）".into()),
                    make_active: false,
                })
            }
            UserWorkingClaimAction::Resume { claim_id } => {
                let existing = self
                    .get_working_claim(&claim_id)?
                    .ok_or_else(|| invariant(format!("unknown_working_claim: {claim_id}")))?;
                if existing.status == WorkingClaimStatus::Promoted {
                    return Err(invariant("cannot resume an already promoted working claim"));
                }
                let restored_status = match existing.status {
                    WorkingClaimStatus::Archived => {
                        if existing.active_probe.is_some() {
                            WorkingClaimStatus::Probing
                        } else if existing.gap_note.is_some() {
                            WorkingClaimStatus::AgreedGap
                        } else {
                            WorkingClaimStatus::Sketching
                        }
                    }
                    other => other,
                };
                self.upsert_working_claim(&UpsertWorkingClaimInput {
                    claim_id: Some(claim_id),
                    inquiry_id: existing.inquiry_id,
                    status: restored_status,
                    user_claim: None,
                    agent_mirror: None,
                    active_probe: None,
                    probe_evidence_ref: None,
                    gap_note: None,
                    ink_ref: None,
                    actor: "user".into(),
                    action: "user_resumed".into(),
                    summary: Some("用户切回当前打磨".into()),
                    make_active: true,
                })
            }
        }
    }
}
