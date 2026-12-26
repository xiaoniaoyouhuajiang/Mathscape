//! Asynchronous agent review state for accepted map objects after substantive
//! user amendments in R4 (C2 / V7: `docs/proposals/participatory-subgraph-v0.1.md` §4.5).
//!
//! Strictly review metadata: never mutates `map_objects` payloads or raises `Trust`.
//! Three honest map states:
//! - mutually converged / confirmed (`None` or `agent_confirmed`)
//! - `pending_agent_review` (user directly amended a substantive mathematical field and accepted)
//! - `counterexample_warning` (agent found a counterexample/gap without overwriting user's map;
//!   learner may keep the object on the map with the warning visible or accept a corrective proposal)

use chrono::Utc;
use mathscape_domain::{AgentReviewState, CommitReceipt, is_substantive_amendment_field};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{SqliteArtifactStore, SqliteStoreError, inquiries::invariant};

pub const REVIEW_STATUS_PENDING: &str = "pending_agent_review";
pub const REVIEW_STATUS_CONFIRMED: &str = "agent_confirmed";
pub const REVIEW_STATUS_COUNTEREXAMPLE: &str = "counterexample_warning";

pub const MAX_REVIEW_NOTE_CHARS: usize = 1_200;
pub const MAX_COUNTEREXAMPLE_CHARS: usize = 1_200;
pub const MAX_REVIEW_EVIDENCE_REF_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentReviewVerdict {
    Confirmed,
    CounterexampleWarning,
}

impl AgentReviewVerdict {
    pub fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "confirmed" => Ok(Self::Confirmed),
            "counterexample_warning" => Ok(Self::CounterexampleWarning),
            other => Err(invariant(format!(
                "invalid review verdict: {other} (expected 'confirmed' or 'counterexample_warning')"
            ))),
        }
    }

    pub fn db_status(self) -> &'static str {
        match self {
            Self::Confirmed => REVIEW_STATUS_CONFIRMED,
            Self::CounterexampleWarning => REVIEW_STATUS_COUNTEREXAMPLE,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapObjectReviewRecord {
    pub object_id: String,
    pub object_revision: String,
    pub status: String,
    pub change_set_id: String,
    pub change_set_version: i64,
    pub amended_fields: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterexample_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_change_set_id: Option<String>,
    pub user_acknowledged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledged_at: Option<String>,
    pub updated_by: String,
    pub created_at: String,
    pub updated_at: String,
}

impl MapObjectReviewRecord {
    pub fn to_domain(&self) -> AgentReviewState {
        AgentReviewState {
            status: self.status.clone(),
            object_revision: self.object_revision.clone(),
            amended_fields: self.amended_fields.clone(),
            agent_note: self.agent_note.clone(),
            counterexample_summary: self.counterexample_summary.clone(),
            evidence_ref: self.evidence_ref.clone(),
            suggested_change_set_id: self.suggested_change_set_id.clone(),
            user_acknowledged: self.user_acknowledged,
            acknowledged_at: self.acknowledged_at.clone(),
            updated_at: self.updated_at.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RecordAgentVerdictInput {
    pub object_id: String,
    pub expected_revision: String,
    pub verdict: AgentReviewVerdict,
    pub note: Option<String>,
    pub counterexample_summary: Option<String>,
    pub evidence_ref: Option<String>,
    pub suggested_change_set_id: Option<String>,
    pub updated_by: String,
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), SqliteStoreError> {
    db.prepare(
        "SELECT object_id, object_revision, status, change_set_id, change_set_version,
                amended_fields_json, agent_note, counterexample_summary, evidence_ref,
                suggested_change_set_id, user_acknowledged, acknowledged_at,
                updated_by, created_at, updated_at
         FROM map_object_review_states LIMIT 0",
    )?;
    Ok(())
}

fn clean_required(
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

fn clean_optional(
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

fn row_to_record(row: &rusqlite::Row<'_>) -> Result<MapObjectReviewRecord, SqliteStoreError> {
    let fields_json: String = row.get(5)?;
    let ack_int: i64 = row.get(10)?;
    Ok(MapObjectReviewRecord {
        object_id: row.get(0)?,
        object_revision: row.get(1)?,
        status: row.get(2)?,
        change_set_id: row.get(3)?,
        change_set_version: row.get(4)?,
        amended_fields: serde_json::from_str(&fields_json)?,
        agent_note: row.get(6)?,
        counterexample_summary: row.get(7)?,
        evidence_ref: row.get(8)?,
        suggested_change_set_id: row.get(9)?,
        user_acknowledged: ack_int != 0,
        acknowledged_at: row.get(11)?,
        updated_by: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn fetch_review_tx(
    db: &Connection,
    object_id: &str,
) -> Result<Option<MapObjectReviewRecord>, SqliteStoreError> {
    db.query_row(
        "SELECT object_id, object_revision, status, change_set_id, change_set_version,
                amended_fields_json, agent_note, counterexample_summary, evidence_ref,
                suggested_change_set_id, user_acknowledged, acknowledged_at,
                updated_by, created_at, updated_at
         FROM map_object_review_states
         WHERE object_id = ?1",
        [object_id],
        |row| Ok(row_to_record(row)),
    )
    .optional()?
    .transpose()
}

/// Extracts substantive amended field names from one serialized `ItemAmendmentSummary` value.
pub(crate) fn substantive_fields_of_amendment(amendment: &Value) -> Vec<String> {
    let kind = amendment.get("kind").and_then(Value::as_str).unwrap_or("");
    let Some(diffs) = amendment.get("diffs").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    for diff in diffs {
        let Some(field) = diff.get("field").and_then(Value::as_str) else {
            continue;
        };
        let flagged = diff
            .get("isSubstantive")
            .or_else(|| diff.get("is_substantive"))
            .and_then(Value::as_bool);
        let substantive = flagged.unwrap_or_else(|| is_substantive_amendment_field(kind, field));
        if substantive && !fields.iter().any(|existing| existing == field) {
            fields.push(field.to_owned());
        }
    }
    fields
}

/// Updates `map_object_review_states` atomically inside an acceptance transaction (C2 / V7):
/// - Substantive user amendment -> marks `pending_agent_review` at the new revision.
/// - Clean non-user-amended acceptance -> clears any stale pending/warning state for the object
///   (e.g., learner accepted a corrective proposal or a converged replacement).
/// - Editorial-only user amendment -> never creates a new `pending_agent_review`; if an existing
///   warning/pending row already exists on the object, advances its `object_revision` so the
///   warning is not silently erased by renaming a label.
pub(crate) fn sync_review_states_after_accept_tx(
    tx: &Transaction<'_>,
    change_set_id: &str,
    change_set_version: i64,
    receipt: &CommitReceipt,
    accepted_amendments: &Map<String, Value>,
    updated_by: &str,
    now: &str,
) -> Result<(), SqliteStoreError> {
    for obj in &receipt.objects {
        if let Some(amend) = accepted_amendments.get(&obj.object_id) {
            let substantive_fields = substantive_fields_of_amendment(amend);
            if !substantive_fields.is_empty() {
                let fields_json = serde_json::to_string(&substantive_fields)?;
                tx.execute(
                    "INSERT INTO map_object_review_states (
                        object_id, object_revision, status, change_set_id, change_set_version,
                        amended_fields_json, agent_note, counterexample_summary, evidence_ref,
                        suggested_change_set_id, user_acknowledged, acknowledged_at,
                        updated_by, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, NULL, NULL, 0, NULL, ?7, ?8, ?8)
                     ON CONFLICT(object_id) DO UPDATE SET
                        object_revision = excluded.object_revision,
                        status = excluded.status,
                        change_set_id = excluded.change_set_id,
                        change_set_version = excluded.change_set_version,
                        amended_fields_json = excluded.amended_fields_json,
                        agent_note = NULL,
                        counterexample_summary = NULL,
                        evidence_ref = NULL,
                        suggested_change_set_id = NULL,
                        user_acknowledged = 0,
                        acknowledged_at = NULL,
                        updated_by = excluded.updated_by,
                        updated_at = excluded.updated_at",
                    params![
                        obj.object_id,
                        obj.current_revision,
                        REVIEW_STATUS_PENDING,
                        change_set_id,
                        change_set_version,
                        fields_json,
                        updated_by,
                        now,
                    ],
                )?;
            } else {
                // Editorial-only edit: keep any pre-existing review state aligned with the new
                // revision, and create nothing if none existed.
                tx.execute(
                    "UPDATE map_object_review_states
                     SET object_revision = ?2, updated_at = ?3
                     WHERE object_id = ?1",
                    params![obj.object_id, obj.current_revision, now],
                )?;
            }
        } else {
            // Mutually accepted without a user amendment (e.g. converged or corrective fix).
            tx.execute(
                "DELETE FROM map_object_review_states WHERE object_id = ?1",
                [&obj.object_id],
            )?;
        }
    }
    Ok(())
}

impl SqliteArtifactStore {
    /// Returns the active review state for `object_id` if present AND aligned with the
    /// object's current active head revision in `map_objects`.
    pub fn get_active_object_review_state(
        &self,
        object_id: &str,
    ) -> Result<Option<MapObjectReviewRecord>, SqliteStoreError> {
        let Some(rec) = fetch_review_tx(&self.connection, object_id)? else {
            return Ok(None);
        };
        let head: Option<(String, String)> = self
            .connection
            .query_row(
                "SELECT m.current_revision, rev.lifecycle
                 FROM map_objects m
                 JOIN map_object_revisions rev
                   ON rev.object_id = m.object_id AND rev.revision_id = m.current_revision
                 WHERE m.object_id = ?1",
                [object_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match head {
            Some((rev, lifecycle)) if lifecycle == "active" && rev == rec.object_revision => {
                Ok(Some(rec))
            }
            _ => Ok(None),
        }
    }

    pub fn get_object_review_state(
        &self,
        object_id: &str,
    ) -> Result<Option<MapObjectReviewRecord>, SqliteStoreError> {
        fetch_review_tx(&self.connection, object_id)
    }

    /// Lists all active map objects currently awaiting asynchronous agent review
    /// (`status = 'pending_agent_review'` and matching current head revision).
    pub fn list_pending_agent_reviews(
        &self,
    ) -> Result<Vec<MapObjectReviewRecord>, SqliteStoreError> {
        let mut stmt = self.connection.prepare(
            "SELECT r.object_id, r.object_revision, r.status, r.change_set_id, r.change_set_version,
                    r.amended_fields_json, r.agent_note, r.counterexample_summary, r.evidence_ref,
                    r.suggested_change_set_id, r.user_acknowledged, r.acknowledged_at,
                    r.updated_by, r.created_at, r.updated_at
             FROM map_object_review_states r
             JOIN map_objects m ON m.object_id = r.object_id
             JOIN map_object_revisions rev
               ON rev.object_id = m.object_id AND rev.revision_id = m.current_revision
             WHERE r.status = ?1
               AND rev.lifecycle = 'active'
               AND m.current_revision = r.object_revision
             ORDER BY r.created_at ASC, r.object_id ASC",
        )?;
        let mut rows = stmt.query([REVIEW_STATUS_PENDING])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row_to_record(row)?);
        }
        Ok(out)
    }

    /// Lists all active map object review states (pending, confirmed, counterexample_warning)
    /// matching current active head revisions.
    pub fn list_active_object_review_states(
        &self,
    ) -> Result<Vec<MapObjectReviewRecord>, SqliteStoreError> {
        let mut stmt = self.connection.prepare(
            "SELECT r.object_id, r.object_revision, r.status, r.change_set_id, r.change_set_version,
                    r.amended_fields_json, r.agent_note, r.counterexample_summary, r.evidence_ref,
                    r.suggested_change_set_id, r.user_acknowledged, r.acknowledged_at,
                    r.updated_by, r.created_at, r.updated_at
             FROM map_object_review_states r
             JOIN map_objects m ON m.object_id = r.object_id
             JOIN map_object_revisions rev
               ON rev.object_id = m.object_id AND rev.revision_id = m.current_revision
             WHERE rev.lifecycle = 'active'
               AND m.current_revision = r.object_revision
             ORDER BY r.updated_at DESC, r.object_id ASC",
        )?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row_to_record(row)?);
        }
        Ok(out)
    }

    /// Records the agent's asynchronous mathematical verdict (`confirmed` or
    /// `counterexample_warning`) for an accepted map object whose substantive fields
    /// were directly amended by the user (C2 / V7).
    ///
    /// Never mutates `map_objects` payloads or raises `Trust`.
    pub fn record_agent_review_verdict(
        &mut self,
        input: &RecordAgentVerdictInput,
    ) -> Result<MapObjectReviewRecord, SqliteStoreError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let head: Option<(String, String)> = tx
            .query_row(
                "SELECT m.current_revision, rev.lifecycle
                 FROM map_objects m
                 JOIN map_object_revisions rev
                   ON rev.object_id = m.object_id AND rev.revision_id = m.current_revision
                 WHERE m.object_id = ?1",
                [&input.object_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((current_revision, lifecycle)) = head else {
            return Err(invariant(format!(
                "unknown_map_object: {}",
                input.object_id
            )));
        };
        if lifecycle != "active" {
            return Err(invariant(format!(
                "inactive_map_object: {} lifecycle is {lifecycle}",
                input.object_id
            )));
        }
        if current_revision != input.expected_revision {
            return Err(invariant(format!(
                "revision_mismatch: expected {}, head is {current_revision}",
                input.expected_revision
            )));
        }

        let existing = fetch_review_tx(&tx, &input.object_id)?;
        let Some(prev) = existing.filter(|r| r.object_revision == current_revision) else {
            return Err(invariant(format!(
                "no_pending_agent_review: {} at {} does not have an active user-amendment review state",
                input.object_id, current_revision
            )));
        };

        let agent_note = clean_optional(input.note.clone(), MAX_REVIEW_NOTE_CHARS, "note")?;
        let (counterexample_summary, evidence_ref, suggested_change_set_id) = match input.verdict {
            AgentReviewVerdict::Confirmed => (None, None, None),
            AgentReviewVerdict::CounterexampleWarning => {
                let raw_summary = input.counterexample_summary.as_deref().ok_or_else(|| {
                    invariant(
                        "counterexample_summary is required when verdict is 'counterexample_warning'",
                    )
                })?;
                let summary = clean_required(
                    raw_summary,
                    MAX_COUNTEREXAMPLE_CHARS,
                    "counterexample_summary",
                )?;
                let evidence_ref = clean_optional(
                    input.evidence_ref.clone(),
                    MAX_REVIEW_EVIDENCE_REF_CHARS,
                    "evidence_ref",
                )?;
                let suggested = clean_optional(
                    input.suggested_change_set_id.clone(),
                    200,
                    "suggested_change_set_id",
                )?;
                (Some(summary), evidence_ref, suggested)
            }
        };

        let next = MapObjectReviewRecord {
            object_id: prev.object_id,
            object_revision: current_revision,
            status: input.verdict.db_status().to_owned(),
            change_set_id: prev.change_set_id,
            change_set_version: prev.change_set_version,
            amended_fields: prev.amended_fields,
            agent_note,
            counterexample_summary,
            evidence_ref,
            suggested_change_set_id,
            user_acknowledged: false,
            acknowledged_at: None,
            updated_by: input.updated_by.clone(),
            created_at: prev.created_at,
            updated_at: now,
        };
        tx.execute(
            "UPDATE map_object_review_states
             SET status = ?2,
                 agent_note = ?3,
                 counterexample_summary = ?4,
                 evidence_ref = ?5,
                 suggested_change_set_id = ?6,
                 user_acknowledged = 0,
                 acknowledged_at = NULL,
                 updated_by = ?7,
                 updated_at = ?8
             WHERE object_id = ?1",
            params![
                next.object_id,
                next.status,
                next.agent_note,
                next.counterexample_summary,
                next.evidence_ref,
                next.suggested_change_set_id,
                next.updated_by,
                next.updated_at,
            ],
        )?;
        tx.commit()?;
        Ok(next)
    }

    /// Learner explicitly acknowledges a `counterexample_warning` and chooses to
    /// keep the object on the map with its warning visibly attached (C2 / V7).
    pub fn acknowledge_object_review_warning(
        &mut self,
        object_id: &str,
        actor: &str,
    ) -> Result<MapObjectReviewRecord, SqliteStoreError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut rec) = fetch_review_tx(&tx, object_id)? else {
            return Err(invariant(format!(
                "no_counterexample_warning: {object_id} has no active review warning"
            )));
        };
        if rec.status != REVIEW_STATUS_COUNTEREXAMPLE {
            return Err(invariant(format!(
                "not_counterexample_warning: {object_id} status is {}, not {REVIEW_STATUS_COUNTEREXAMPLE}",
                rec.status
            )));
        }
        rec.user_acknowledged = true;
        rec.acknowledged_at = Some(now.clone());
        rec.updated_by = actor.to_owned();
        rec.updated_at = now.clone();
        tx.execute(
            "UPDATE map_object_review_states
             SET user_acknowledged = 1, acknowledged_at = ?2, updated_by = ?3, updated_at = ?4
             WHERE object_id = ?1",
            params![
                rec.object_id,
                rec.acknowledged_at,
                rec.updated_by,
                rec.updated_at
            ],
        )?;
        tx.commit()?;
        Ok(rec)
    }
}
