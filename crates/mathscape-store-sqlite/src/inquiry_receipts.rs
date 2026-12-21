//! Demonstration receipts of an inquiry (`inquiry_receipts`, migration 0030;
//! docs/proposals/inquiry-anchored-learning-map-v0.1.md §4).
//!
//! A receipt is what the user produced to show they understand their own
//! question: an explanation, an example or exercise, a handwritten snapshot,
//! or Sage / Lean code. Body and source are frozen when it is recorded; only
//! the user's self-assessment and what it covers change later. Agents give
//! listener feedback in a dialogue round; Desktop copies that reply here.
//! Nothing here touches the map.
//!
//! What a receipt covers (migration 0035, docs/proposals/expansion-flow-v0.2.md
//! §9, decision V1): only accepted map objects, each pinned to the revision
//! current when the user confirmed it. Staged proposal items cannot be covered.
//! Older receipts may still list whole change sets in `covers`; those are kept
//! as they were and may only be removed, never added.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::SqliteStoreError;
use crate::inquiries::{InquiryStatus, get_inquiry, invariant};

const MAX_BODY_CHARS: usize = 20_000;
const MAX_FEEDBACK_CHARS: usize = 40_000;
const MAX_COVERS: usize = 40;
const MAX_SHELF_REFS: usize = 20;
const MAX_SHELF_PATH_CHARS: usize = 320;
const MAX_FEEDBACK_ROUNDS: usize = 20;
/// Lifecycles of a map object revision that can no longer be newly covered.
const RETIRED_LIFECYCLES: [&str; 3] = ["deprecated", "superseded", "rejected"];

/// What the user produced. Grouped in Desktop as explanation (`explain_back`,
/// `essay`, `note`), example (`worked_example`, `exercise`), `ink` and code
/// (`sage`, `lean`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptForm {
    ExplainBack,
    Essay,
    Note,
    WorkedExample,
    Exercise,
    Ink,
    Sage,
    Lean,
}

impl ReceiptForm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExplainBack => "explain_back",
            Self::Essay => "essay",
            Self::Note => "note",
            Self::WorkedExample => "worked_example",
            Self::Exercise => "exercise",
            Self::Ink => "ink",
            Self::Sage => "sage",
            Self::Lean => "lean",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        serde_json::from_value(serde_json::Value::String(raw.to_owned())).map_err(|_| {
            SqliteStoreError::InvalidStoredValue {
                field: "inquiry_receipts.form",
                value: raw.to_owned(),
            }
        })
    }
}

/// Where the receipt came from. A handwritten receipt cites an immutable ink
/// snapshot; the title and label are copied for display.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReceiptSource {
    /// Written in the receipt form.
    Typed,
    /// One of the user's own dialogue messages, copied when saved.
    Message { thread_id: String, ts: String },
    InkSnapshot {
        snapshot_id: String,
        document_id: String,
        #[serde(default)]
        document_title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelfAssessment {
    Understood,
    Partly,
    NotYet,
}

impl SelfAssessment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Understood => "understood",
            Self::Partly => "partly",
            Self::NotYet => "not_yet",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        Ok(match raw {
            "understood" => Self::Understood,
            "partly" => Self::Partly,
            "not_yet" => Self::NotYet,
            other => {
                return Err(SqliteStoreError::InvalidStoredValue {
                    field: "inquiry_receipts.self_assessment",
                    value: other.to_owned(),
                });
            }
        })
    }
}

/// A `sage.probe` / `lean.check` call the listener made in its round. The
/// status is the tool call's, not a verdict on the user's understanding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MachineCheck {
    pub tool: String,
    #[serde(default)]
    pub args_summary: String,
    pub status: String,
}

/// The listener's reply to one "讲给小π听" round, copied by Desktop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ListenerFeedback {
    pub text: String,
    pub round_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `completed`, `cancelled` or `failed`.
    pub outcome: String,
    #[serde(default)]
    pub machine_checks: Vec<MachineCheck>,
    pub at: String,
}

/// An accepted map object a receipt covers, pinned to the revision the user
/// confirmed. A later edit of the object leaves this revision behind until the
/// user reconfirms it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoveredObject {
    pub object_id: String,
    pub revision_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryReceipt {
    pub receipt_id: String,
    pub inquiry_id: String,
    pub form: ReceiptForm,
    /// Frozen text or code; for `ink`, an optional caption.
    pub body: String,
    pub source: ReceiptSource,
    /// Legacy: whole change sets an older receipt covers. Kept as recorded;
    /// it can only shrink.
    pub covers: Vec<String>,
    /// Accepted map objects this demonstration covers, with confirmed revisions.
    #[serde(default)]
    pub covered_objects: Vec<CoveredObject>,
    /// Problem shelf files (`shelf/...`) cited by this demonstration receipt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced_shelf_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_assessment: Option<SelfAssessment>,
    /// Oldest first; one entry per listening round.
    pub listener_feedback: Vec<ListenerFeedback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn_at: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewReceipt {
    pub inquiry_id: String,
    pub form: ReceiptForm,
    #[serde(default)]
    pub body: String,
    pub source: ReceiptSource,
    /// Must stay empty: new receipts cover accepted objects only.
    #[serde(default)]
    pub covers: Vec<String>,
    /// Accepted map object ids; the store pins each to its current revision.
    #[serde(default)]
    pub covered_objects: Vec<String>,
    #[serde(default)]
    pub referenced_shelf_paths: Vec<String>,
    #[serde(default)]
    pub self_assessment: Option<SelfAssessment>,
}

/// What the user may change after recording: the self-assessment (`Some(None)`
/// clears it), legacy change sets (removal only), covered objects (kept ids
/// keep their pinned revision, new ids take the current one), objects to
/// reconfirm at their current revision, and referenced shelf files.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptUpdate {
    pub receipt_id: String,
    #[serde(default, with = "double_option")]
    pub self_assessment: Option<Option<SelfAssessment>>,
    #[serde(default)]
    pub covers: Option<Vec<String>>,
    #[serde(default)]
    pub covered_objects: Option<Vec<String>>,
    #[serde(default)]
    pub reconfirm_objects: Vec<String>,
    #[serde(default)]
    pub referenced_shelf_paths: Option<Vec<String>>,
}

mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, T: Serialize>(
        value: &Option<Option<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            None => serializer.serialize_none(),
            Some(inner) => inner.serialize(serializer),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

const SELECT_RECEIPT: &str = "SELECT receipt_id, inquiry_id, form, body, source_json, covers_json,
    self_assessment, listener_feedback_json, withdrawn_at, created_by, created_at, updated_at,
    referenced_shelf_paths_json, covered_objects_json
    FROM inquiry_receipts";

pub(crate) fn validate_schema(connection: &Connection) -> Result<(), SqliteStoreError> {
    let exists: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'inquiry_receipts'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(SqliteStoreError::MissingSchemaObject {
            object_kind: "table",
            name: "inquiry_receipts",
        });
    }
    connection.prepare(&format!("{SELECT_RECEIPT} LIMIT 0"))?;
    Ok(())
}

fn read_receipts(
    connection: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<InquiryReceipt>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!("{SELECT_RECEIPT} {filter}"))?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, Option<String>>(8)?,
            row.get::<_, String>(9)?,
            row.get::<_, String>(10)?,
            row.get::<_, String>(11)?,
            row.get::<_, String>(12)?,
            row.get::<_, String>(13)?,
        ))
    })?;
    rows.map(|row| {
        let (
            id,
            inquiry,
            form,
            body,
            source,
            covers,
            assessment,
            feedback,
            withdrawn,
            by,
            at,
            up,
            shelf_refs,
            objects,
        ) = row?;
        Ok(InquiryReceipt {
            receipt_id: id,
            inquiry_id: inquiry,
            form: ReceiptForm::parse(&form)?,
            body,
            source: serde_json::from_str(&source)?,
            covers: serde_json::from_str(&covers)?,
            covered_objects: serde_json::from_str(&objects)?,
            referenced_shelf_paths: serde_json::from_str(&shelf_refs)?,
            self_assessment: assessment
                .as_deref()
                .map(SelfAssessment::parse)
                .transpose()?,
            listener_feedback: serde_json::from_str(&feedback)?,
            withdrawn_at: withdrawn,
            created_by: by,
            created_at: at,
            updated_at: up,
        })
    })
    .collect()
}

/// Every receipt, withdrawn ones included, oldest first.
pub(crate) fn list_receipts(
    connection: &Connection,
) -> Result<Vec<InquiryReceipt>, SqliteStoreError> {
    read_receipts(connection, "ORDER BY created_at ASC, receipt_id ASC", [])
}

pub(crate) fn get_receipt(
    connection: &Connection,
    receipt_id: &str,
) -> Result<Option<InquiryReceipt>, SqliteStoreError> {
    Ok(
        read_receipts(connection, "WHERE receipt_id = ?1", [receipt_id])?
            .into_iter()
            .next(),
    )
}

/// Ids of the inquiry's live receipts the user self-assessed `understood`.
pub(crate) fn understood_receipt_ids(
    connection: &Connection,
    inquiry_id: &str,
) -> Result<Vec<String>, SqliteStoreError> {
    let mut stmt = connection.prepare(
        "SELECT receipt_id FROM inquiry_receipts
         WHERE inquiry_id = ?1 AND self_assessment = 'understood' AND withdrawn_at IS NULL
         ORDER BY created_at ASC, receipt_id ASC",
    )?;
    let ids = stmt.query_map([inquiry_id], |row| row.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// Ids of live `understood` receipts owned by direct sub-inquiries that have
/// Live `understood` receipt ids belonging to any answered descendant
/// sub-inquiry of `parent_inquiry_id` (up to the 3-level hierarchy cap). These
/// allow an umbrella parent inquiry to resolve without duplicating receipts.
pub(crate) fn answered_children_understood_receipt_ids(
    connection: &Connection,
    parent_inquiry_id: &str,
) -> Result<Vec<String>, SqliteStoreError> {
    let mut stmt = connection.prepare(
        "WITH RECURSIVE descendants(inquiry_id, status) AS (
             SELECT inquiry_id, status FROM inquiries WHERE parent_id = ?1
             UNION ALL
             SELECT c.inquiry_id, c.status FROM inquiries c
             JOIN descendants d ON c.parent_id = d.inquiry_id
         )
         SELECT r.receipt_id
         FROM inquiry_receipts r
         JOIN descendants d ON d.inquiry_id = r.inquiry_id
         WHERE d.status = 'answered'
           AND r.self_assessment = 'understood'
           AND r.withdrawn_at IS NULL
         ORDER BY r.created_at ASC, r.receipt_id ASC",
    )?;
    let ids = stmt.query_map([parent_inquiry_id], |row| row.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// Legacy change-set covers can only be removed (V1): the result must be a
/// subset of what the receipt already lists.
fn check_legacy_covers(
    previous: &[String],
    covers: &[String],
) -> Result<Vec<String>, SqliteStoreError> {
    let mut out: Vec<String> = vec![];
    for id in covers.iter().map(|id| id.trim()) {
        if !previous.iter().any(|kept| kept == id) {
            return Err(invariant(format!(
                "change set {id} cannot be added; a receipt covers accepted map objects only"
            )));
        }
        if !out.iter().any(|seen| seen == id) {
            out.push(id.to_owned());
        }
    }
    Ok(out)
}

/// Current revision of an accepted, still live map object.
fn live_object_revision(
    connection: &Connection,
    object_id: &str,
) -> Result<String, SqliteStoreError> {
    let row: Option<(String, String)> = connection
        .query_row(
            "SELECT o.current_revision, r.lifecycle
             FROM map_objects o JOIN map_object_revisions r
               ON r.object_id = o.object_id AND r.revision_id = o.current_revision
             WHERE o.object_id = ?1",
            [object_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match row {
        None => Err(invariant(format!(
            "{object_id} is not an accepted map object; accept it before covering it"
        ))),
        Some((_, lifecycle)) if RETIRED_LIFECYCLES.contains(&lifecycle.as_str()) => Err(invariant(
            format!("{object_id} is retired ({lifecycle}) and cannot be covered"),
        )),
        Some((revision, _)) => Ok(revision),
    }
}

/// Resolves the requested object ids against the map. Ids already covered keep
/// their pinned revision unless reconfirmed; new and reconfirmed ids must be
/// accepted and live, and take the current revision.
fn check_covered_objects(
    connection: &Connection,
    previous: &[CoveredObject],
    requested: &[String],
    reconfirm: &[String],
) -> Result<Vec<CoveredObject>, SqliteStoreError> {
    let mut out: Vec<CoveredObject> = vec![];
    for id in requested.iter().map(|id| id.trim()) {
        if id.is_empty() {
            return Err(invariant("a covered object id is empty"));
        }
        if out.iter().any(|seen| seen.object_id == id) {
            continue;
        }
        let kept = previous.iter().find(|object| object.object_id == id);
        let revision_id = match kept {
            Some(object) if !reconfirm.iter().any(|again| again.trim() == id) => {
                object.revision_id.clone()
            }
            _ => live_object_revision(connection, id)?,
        };
        out.push(CoveredObject {
            object_id: id.to_owned(),
            revision_id,
        });
    }
    if let Some(stray) = reconfirm
        .iter()
        .map(|id| id.trim())
        .find(|id| !out.iter().any(|object| object.object_id == *id))
    {
        return Err(invariant(format!(
            "{stray} is not covered by this receipt and cannot be reconfirmed"
        )));
    }
    if out.len() > MAX_COVERS {
        return Err(invariant(format!(
            "a receipt covers at most {MAX_COVERS} map objects"
        )));
    }
    Ok(out)
}

fn check_shelf_paths(paths: &[String]) -> Result<Vec<String>, SqliteStoreError> {
    if paths.len() > MAX_SHELF_REFS {
        return Err(invariant(format!(
            "a receipt references at most {MAX_SHELF_REFS} shelf files"
        )));
    }
    let mut out: Vec<String> = vec![];
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_SHELF_PATH_CHARS
            || !trimmed.starts_with("shelf/")
            || trimmed.ends_with('/')
            || trimmed.contains('\\')
            || trimmed.chars().any(char::is_control)
        {
            return Err(invariant(format!(
                "invalid receipt shelf reference {raw:?}: expected workspace-relative shelf/... path"
            )));
        }
        let segments: Vec<&str> = trimmed.split('/').collect();
        if segments.len() < 2
            || segments
                .iter()
                .any(|seg| seg.is_empty() || *seg == "." || *seg == "..")
        {
            return Err(invariant(format!(
                "invalid receipt shelf reference {raw:?}: contains illegal path segment"
            )));
        }
        if !out.iter().any(|seen| seen == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    Ok(out)
}

fn check_source(
    connection: &Connection,
    form: ReceiptForm,
    body: &str,
    source: &ReceiptSource,
) -> Result<(), SqliteStoreError> {
    match (form, source) {
        (
            ReceiptForm::Ink,
            ReceiptSource::InkSnapshot {
                snapshot_id,
                document_id,
                ..
            },
        ) => {
            let stored: Option<String> = connection
                .query_row(
                    "SELECT document_id FROM ink_snapshots WHERE snapshot_id = ?1",
                    [snapshot_id],
                    |row| row.get(0),
                )
                .optional()?;
            match stored {
                Some(stored) if &stored == document_id => Ok(()),
                Some(_) => Err(invariant(format!(
                    "ink snapshot {snapshot_id} does not belong to note {document_id}"
                ))),
                None => Err(invariant(format!(
                    "ink snapshot {snapshot_id} does not exist"
                ))),
            }
        }
        (ReceiptForm::Ink, _) => Err(invariant("a handwritten receipt cites an ink snapshot")),
        (_, ReceiptSource::InkSnapshot { .. }) => Err(invariant(
            "only a handwritten receipt cites an ink snapshot",
        )),
        (_, ReceiptSource::Message { thread_id, ts })
            if thread_id.trim().is_empty() || ts.trim().is_empty() =>
        {
            Err(invariant("a message receipt names its thread and time"))
        }
        _ if body.is_empty() => Err(invariant("a receipt needs a body")),
        _ => Ok(()),
    }
}

fn clean_body(body: &str) -> Result<String, SqliteStoreError> {
    // Code keeps its indentation; only trailing whitespace and outer blank
    // lines are dropped.
    let body = body.trim_end().trim_start_matches(['\n', '\r']);
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(invariant(format!(
            "a receipt body is longer than {MAX_BODY_CHARS} characters"
        )));
    }
    Ok(body.to_owned())
}

pub(crate) fn create_receipt(
    connection: &mut Connection,
    receipt_id: &str,
    input: &NewReceipt,
    created_by: &str,
    at: &str,
) -> Result<InquiryReceipt, SqliteStoreError> {
    let body = clean_body(&input.body)?;
    let tx = connection.transaction()?;
    let inquiry = get_inquiry(&tx, &input.inquiry_id)?
        .ok_or_else(|| invariant(format!("inquiry {} does not exist", input.inquiry_id)))?;
    check_source(&tx, input.form, &body, &input.source)?;
    let covers = check_legacy_covers(&[], &input.covers)?;
    let covered_objects = check_covered_objects(&tx, &[], &input.covered_objects, &[])?;
    let shelf_refs = check_shelf_paths(&input.referenced_shelf_paths)?;
    tx.execute(
        "INSERT INTO inquiry_receipts(receipt_id, inquiry_id, form, body, source_json,
             covers_json, self_assessment, listener_feedback_json, withdrawn_at, created_by,
             created_at, updated_at, referenced_shelf_paths_json, covered_objects_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', NULL, ?8, ?9, ?9, ?10, ?11)",
        params![
            receipt_id,
            inquiry.inquiry_id,
            input.form.as_str(),
            body,
            serde_json::to_string(&input.source)?,
            serde_json::to_string(&covers)?,
            input.self_assessment.map(SelfAssessment::as_str),
            created_by,
            at,
            serde_json::to_string(&shelf_refs)?,
            serde_json::to_string(&covered_objects)?,
        ],
    )?;
    let created = get_receipt(&tx, receipt_id)?.ok_or_else(|| invariant("receipt vanished"))?;
    tx.commit()?;
    Ok(created)
}

fn live_receipt(
    tx: &Transaction<'_>,
    receipt_id: &str,
) -> Result<InquiryReceipt, SqliteStoreError> {
    let receipt = get_receipt(tx, receipt_id)?
        .ok_or_else(|| invariant(format!("receipt {receipt_id} does not exist")))?;
    if receipt.withdrawn_at.is_some() {
        return Err(invariant(format!("receipt {receipt_id} was withdrawn")));
    }
    Ok(receipt)
}

/// An answered inquiry keeps at least one understood receipt: taking the last
/// one away needs the user to reopen the inquiry first. Also protects an
/// answered parent inquiry whose resolution is backed solely by this receipt.
fn keep_answered_backed(
    tx: &Transaction<'_>,
    receipt: &InquiryReceipt,
) -> Result<(), SqliteStoreError> {
    if receipt.self_assessment != Some(SelfAssessment::Understood) {
        return Ok(());
    }
    let owner = get_inquiry(tx, &receipt.inquiry_id)?;
    let answered = owner
        .as_ref()
        .is_some_and(|inquiry| inquiry.status == InquiryStatus::Answered);
    let others = understood_receipt_ids(tx, &receipt.inquiry_id)?
        .into_iter()
        .any(|id| id != receipt.receipt_id);
    if answered && !others {
        return Err(invariant(
            "this is the last understood receipt of an answered inquiry; reopen the inquiry first",
        ));
    }
    let mut cursor = owner.and_then(|inquiry| inquiry.parent_id);
    let mut hops = 0;
    while let Some(ancestor_id) = cursor {
        hops += 1;
        if hops > 4 {
            break;
        }
        let Some(ancestor) = get_inquiry(tx, &ancestor_id)? else {
            break;
        };
        if ancestor.status == InquiryStatus::Answered {
            let ancestor_has_own = !understood_receipt_ids(tx, &ancestor_id)?.is_empty();
            let other_descendant_backing =
                answered_children_understood_receipt_ids(tx, &ancestor_id)?
                    .into_iter()
                    .any(|id| id != receipt.receipt_id);
            if !ancestor_has_own && !other_descendant_backing {
                return Err(invariant(
                    "this is the last understood receipt backing the answered parent inquiry; reopen the parent inquiry first",
                ));
            }
        }
        cursor = ancestor.parent_id;
    }
    Ok(())
}

pub(crate) fn update_receipt(
    connection: &mut Connection,
    update: &ReceiptUpdate,
    at: &str,
) -> Result<InquiryReceipt, SqliteStoreError> {
    let tx = connection.transaction()?;
    let mut receipt = live_receipt(&tx, &update.receipt_id)?;
    if let Some(assessment) = update.self_assessment
        && assessment != receipt.self_assessment
    {
        keep_answered_backed(&tx, &receipt)?;
        receipt.self_assessment = assessment;
    }
    if let Some(covers) = &update.covers {
        receipt.covers = check_legacy_covers(&receipt.covers, covers)?;
    }
    if update.covered_objects.is_some() || !update.reconfirm_objects.is_empty() {
        let requested: Vec<String> = match &update.covered_objects {
            Some(ids) => ids.clone(),
            None => receipt
                .covered_objects
                .iter()
                .map(|object| object.object_id.clone())
                .collect(),
        };
        receipt.covered_objects = check_covered_objects(
            &tx,
            &receipt.covered_objects,
            &requested,
            &update.reconfirm_objects,
        )?;
    }
    if let Some(shelf_refs) = &update.referenced_shelf_paths {
        receipt.referenced_shelf_paths = check_shelf_paths(shelf_refs)?;
    }
    tx.execute(
        "UPDATE inquiry_receipts
         SET self_assessment = ?2, covers_json = ?3, referenced_shelf_paths_json = ?4,
             covered_objects_json = ?5, updated_at = ?6
         WHERE receipt_id = ?1",
        params![
            receipt.receipt_id,
            receipt.self_assessment.map(SelfAssessment::as_str),
            serde_json::to_string(&receipt.covers)?,
            serde_json::to_string(&receipt.referenced_shelf_paths)?,
            serde_json::to_string(&receipt.covered_objects)?,
            at,
        ],
    )?;
    receipt.updated_at = at.to_owned();
    tx.commit()?;
    Ok(receipt)
}

/// The user withdraws a receipt (kept, hidden from requirements).
pub(crate) fn withdraw_receipt(
    connection: &mut Connection,
    receipt_id: &str,
    at: &str,
) -> Result<InquiryReceipt, SqliteStoreError> {
    let tx = connection.transaction()?;
    let mut receipt = live_receipt(&tx, receipt_id)?;
    keep_answered_backed(&tx, &receipt)?;
    tx.execute(
        "UPDATE inquiry_receipts SET withdrawn_at = ?2, updated_at = ?2 WHERE receipt_id = ?1",
        params![receipt_id, at],
    )?;
    receipt.withdrawn_at = Some(at.to_owned());
    receipt.updated_at = at.to_owned();
    tx.commit()?;
    Ok(receipt)
}

/// Appends the listener's reply of one round (written by Desktop, never by
/// an agent tool). A repeated round id replaces its earlier entry.
pub(crate) fn append_feedback(
    connection: &mut Connection,
    receipt_id: &str,
    feedback: &ListenerFeedback,
) -> Result<InquiryReceipt, SqliteStoreError> {
    let text: String = feedback
        .text
        .trim()
        .chars()
        .take(MAX_FEEDBACK_CHARS)
        .collect();
    if text.is_empty() {
        return Err(invariant("listener feedback is empty"));
    }
    let tx = connection.transaction()?;
    let mut receipt = live_receipt(&tx, receipt_id)?;
    receipt
        .listener_feedback
        .retain(|entry| entry.round_id != feedback.round_id);
    receipt.listener_feedback.push(ListenerFeedback {
        text,
        ..feedback.clone()
    });
    let excess = receipt
        .listener_feedback
        .len()
        .saturating_sub(MAX_FEEDBACK_ROUNDS);
    receipt.listener_feedback.drain(..excess);
    tx.execute(
        "UPDATE inquiry_receipts SET listener_feedback_json = ?2 WHERE receipt_id = ?1",
        params![
            receipt_id,
            serde_json::to_string(&receipt.listener_feedback)?
        ],
    )?;
    tx.commit()?;
    Ok(receipt)
}
