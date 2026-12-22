//! Learner-layer questions (`inquiries`, `inquiry_links`, migration 0029;
//! status history and resolution, migration 0030).
//!
//! An inquiry is the user's own question, owned by the user and never part of
//! the map (docs/proposals/inquiry-anchored-learning-map-v0.1.md §2). Change
//! sets point at it through `serves`; a proposal that serves no inquiry
//! leaves an exploration record (`inquiry_id IS NULL`) the user may attach to
//! an inquiry later.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SqliteStoreError;

/// Longest exploration note kept from a proposal's rationale, in chars.
const EXPLORATION_NOTE_CHARS: usize = 200;
const MAX_INQUIRY_TEXT_CHARS: usize = 4000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InquiryMode {
    Mastery,
    Unblock,
    Perspective,
}

impl InquiryMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mastery => "mastery",
            Self::Unblock => "unblock",
            Self::Perspective => "perspective",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        Ok(match raw {
            "mastery" => Self::Mastery,
            "unblock" => Self::Unblock,
            "perspective" => Self::Perspective,
            other => {
                return Err(SqliteStoreError::InvalidStoredValue {
                    field: "inquiries.mode",
                    value: other.to_owned(),
                });
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InquiryStatus {
    Open,
    Narrowed,
    /// Set only by [`resolve_inquiry`]: the user marks it understood with at
    /// least one of their own receipts self-assessed `understood`.
    Answered,
    Dormant,
    Dropped,
}

impl InquiryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Narrowed => "narrowed",
            Self::Answered => "answered",
            Self::Dormant => "dormant",
            Self::Dropped => "dropped",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        Ok(match raw {
            "open" => Self::Open,
            "narrowed" => Self::Narrowed,
            "answered" => Self::Answered,
            "dormant" => Self::Dormant,
            "dropped" => Self::Dropped,
            other => {
                return Err(SqliteStoreError::InvalidStoredValue {
                    field: "inquiries.status",
                    value: other.to_owned(),
                });
            }
        })
    }
}

/// What an inquiry is about: a map object or a handwritten note.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InquiryAnchor {
    MapObject { object_id: String },
    InkNote { document_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryModeChange {
    pub mode: InquiryMode,
    pub at: String,
}

/// One status decision of the user; `summary` is the resolution summary
/// when the inquiry was marked answered.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryStatusChange {
    pub status: InquiryStatus,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Why the user considers the inquiry answered: their receipts self-assessed
/// `understood` at that moment, and an optional summary in their own words.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryResolution {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub receipt_ids: Vec<String>,
    pub at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Inquiry {
    pub inquiry_id: String,
    /// The user's own words, never rewritten by an agent.
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refined_text: Option<String>,
    pub mode: InquiryMode,
    pub status: InquiryStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub anchors: Vec<InquiryAnchor>,
    pub mode_history: Vec<InquiryModeChange>,
    #[serde(default)]
    pub status_history: Vec<InquiryStatusChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<InquiryResolution>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewInquiry {
    pub text: String,
    #[serde(default)]
    pub refined_text: Option<String>,
    pub mode: InquiryMode,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub anchors: Vec<InquiryAnchor>,
}

/// Field-wise update; `None` keeps a field. `Some(None)` clears an optional one.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InquiryUpdate {
    pub inquiry_id: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default, with = "double_option")]
    pub refined_text: Option<Option<String>>,
    #[serde(default)]
    pub mode: Option<InquiryMode>,
    #[serde(default)]
    pub status: Option<InquiryStatus>,
    #[serde(default, with = "double_option")]
    pub parent_id: Option<Option<String>>,
    #[serde(default)]
    pub anchors: Option<Vec<InquiryAnchor>>,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InquiryLinkOrigin {
    /// From `propose_changes.serves`; follows the change set's active version.
    Proposal,
    /// Attached by the user in Desktop.
    User,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryLink {
    pub link_id: String,
    pub change_set_id: String,
    pub investigation_id: String,
    /// `None`: an exploration record.
    pub inquiry_id: Option<String>,
    pub origin: InquiryLinkOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub recorded_at: String,
    pub recorded_by: String,
}

/// What a proposal declares it serves (`propose_changes.serves`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProposalServes {
    Inquiries(Vec<String>),
    /// `serves: "exploration"`, or no `serves` at all.
    Exploration,
}

impl ProposalServes {
    /// Reads `serves` from a stored proposal JSON.
    pub fn of_proposal(proposal: &Value) -> Self {
        match &proposal["serves"] {
            Value::Array(ids) => {
                let ids: Vec<String> = ids
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                if ids.is_empty() {
                    Self::Exploration
                } else {
                    Self::Inquiries(ids)
                }
            }
            _ => Self::Exploration,
        }
    }
}

pub(crate) fn invariant(message: impl Into<String>) -> SqliteStoreError {
    SqliteStoreError::InquiryInvariant(message.into())
}

pub(crate) fn clean_text(text: &str, field: &str) -> Result<String, SqliteStoreError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(invariant(format!("{field} must not be empty")));
    }
    if text.chars().count() > MAX_INQUIRY_TEXT_CHARS {
        return Err(invariant(format!(
            "{field} is longer than {MAX_INQUIRY_TEXT_CHARS} characters"
        )));
    }
    Ok(text.to_owned())
}

pub(crate) fn clean_optional(
    text: Option<&str>,
    field: &str,
) -> Result<Option<String>, SqliteStoreError> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => clean_text(text, field).map(Some),
        None => Ok(None),
    }
}

fn link_id(change_set_id: &str, inquiry_id: Option<&str>, origin: InquiryLinkOrigin) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for part in [change_set_id, inquiry_id.unwrap_or(""), origin_str(origin)] {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    format!("mathscape:inquiry-link/{:x}", hasher.finalize())
}

fn origin_str(origin: InquiryLinkOrigin) -> &'static str {
    match origin {
        InquiryLinkOrigin::Proposal => "proposal",
        InquiryLinkOrigin::User => "user",
    }
}

const SELECT_INQUIRY: &str = "SELECT inquiry_id, text, refined_text, mode, status, parent_id,
    anchors_json, mode_history_json, created_by, created_at, updated_at, status_history_json,
    resolution_json FROM inquiries";
const SELECT_LINK: &str = "SELECT link_id, change_set_id, investigation_id, inquiry_id, origin,
    note, recorded_at, recorded_by FROM inquiry_links";

pub(crate) fn validate_schema(connection: &Connection) -> Result<(), SqliteStoreError> {
    for name in ["inquiries", "inquiry_links"] {
        let exists: Option<i64> = connection
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [name],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(SqliteStoreError::MissingSchemaObject {
                object_kind: "table",
                name: if name == "inquiries" {
                    "inquiries"
                } else {
                    "inquiry_links"
                },
            });
        }
    }
    connection.prepare(&format!("{SELECT_INQUIRY} LIMIT 0"))?;
    connection.prepare(&format!("{SELECT_LINK} LIMIT 0"))?;
    Ok(())
}

type InquiryRow = (
    String,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn inquiry_of(row: InquiryRow) -> Result<Inquiry, SqliteStoreError> {
    let (
        id,
        text,
        refined,
        mode,
        status,
        parent,
        anchors,
        history,
        by,
        created,
        updated,
        status_history,
        resolution,
    ) = row;
    Ok(Inquiry {
        inquiry_id: id,
        text,
        refined_text: refined,
        mode: InquiryMode::parse(&mode)?,
        status: InquiryStatus::parse(&status)?,
        parent_id: parent,
        anchors: serde_json::from_str(&anchors)?,
        mode_history: serde_json::from_str(&history)?,
        status_history: serde_json::from_str(&status_history)?,
        resolution: resolution
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?,
        created_by: by,
        created_at: created,
        updated_at: updated,
    })
}

fn read_inquiries(
    connection: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<Inquiry>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!("{SELECT_INQUIRY} {filter}"))?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
            row.get(8)?,
            row.get(9)?,
            row.get(10)?,
            row.get(11)?,
            row.get(12)?,
        ))
    })?;
    rows.map(|row| inquiry_of(row?)).collect()
}

pub(crate) fn list_inquiries(connection: &Connection) -> Result<Vec<Inquiry>, SqliteStoreError> {
    read_inquiries(connection, "ORDER BY created_at ASC, inquiry_id ASC", [])
}

pub(crate) fn get_inquiry(
    connection: &Connection,
    inquiry_id: &str,
) -> Result<Option<Inquiry>, SqliteStoreError> {
    Ok(
        read_inquiries(connection, "WHERE inquiry_id = ?1", [inquiry_id])?
            .into_iter()
            .next(),
    )
}

/// Maximum allowed inquiry nesting depth (0 = root, 1 = sub-inquiry, 2 = leaf
/// sub-inquiry — i.e., at most 3 levels: root -> stage -> focused blocker).
pub const MAX_INQUIRY_DEPTH: usize = 2;

fn subtree_height(connection: &Connection, inquiry_id: &str) -> Result<usize, SqliteStoreError> {
    let mut stmt = connection.prepare("SELECT inquiry_id FROM inquiries WHERE parent_id = ?1")?;
    let children: Vec<String> = stmt
        .query_map([inquiry_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut best = 0;
    for child in children {
        let mut child_stmt =
            connection.prepare("SELECT inquiry_id FROM inquiries WHERE parent_id = ?1")?;
        let grandchildren: Vec<String> = child_stmt
            .query_map([&child], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let h = if grandchildren.is_empty() { 1 } else { 2 };
        if h > best {
            best = h;
        }
    }
    Ok(best)
}

/// A parent must exist, must not make the inquiry its own ancestor, and the
/// resulting tree depth (ancestor count + 1 + subtree height) must stay within
/// 3 levels (depth 0 -> 1 -> 2).
fn check_parent(
    connection: &Connection,
    inquiry_id: &str,
    parent: Option<&str>,
) -> Result<(), SqliteStoreError> {
    let Some(parent_id) = parent else {
        return Ok(());
    };
    if parent_id == inquiry_id {
        return Err(invariant("an inquiry cannot be its own ancestor"));
    }
    // Walk up from `parent_id` to find its depth and check for cycles.
    let mut cursor = parent_id.to_owned();
    let mut parent_depth: usize = 0;
    loop {
        let next_parent: Option<String> = connection
            .query_row(
                "SELECT parent_id FROM inquiries WHERE inquiry_id = ?1",
                [&cursor],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .ok_or_else(|| invariant(format!("parent inquiry {cursor} does not exist")))?;
        match next_parent {
            None => break,
            Some(ancestor) => {
                if ancestor == inquiry_id {
                    return Err(invariant("an inquiry cannot be its own ancestor"));
                }
                parent_depth += 1;
                if parent_depth >= MAX_INQUIRY_DEPTH {
                    return Err(invariant(
                        "inquiries support at most 3 levels (root -> sub-inquiry -> leaf); attach to a higher inquiry instead",
                    ));
                }
                cursor = ancestor;
            }
        }
    }
    let height = subtree_height(connection, inquiry_id)?;
    if parent_depth + 1 + height > MAX_INQUIRY_DEPTH {
        return Err(invariant(
            "reparenting this inquiry would exceed the 3-level nesting limit",
        ));
    }
    Ok(())
}

fn check_anchors(anchors: &[InquiryAnchor]) -> Result<(), SqliteStoreError> {
    for anchor in anchors {
        let id = match anchor {
            InquiryAnchor::MapObject { object_id } => object_id,
            InquiryAnchor::InkNote { document_id } => document_id,
        };
        if id.trim().is_empty() {
            return Err(invariant("an inquiry anchor needs an id"));
        }
    }
    Ok(())
}

fn refuse_answered(status: InquiryStatus) -> Result<(), SqliteStoreError> {
    if status == InquiryStatus::Answered {
        return Err(invariant(
            "an inquiry is marked answered only by resolving it with the user's own understood receipt",
        ));
    }
    Ok(())
}

fn write_inquiry(
    tx: &Transaction<'_>,
    inquiry: &Inquiry,
    at: &str,
) -> Result<(), SqliteStoreError> {
    tx.execute(
        "UPDATE inquiries SET text = ?2, refined_text = ?3, mode = ?4, status = ?5,
             parent_id = ?6, anchors_json = ?7, mode_history_json = ?8, updated_at = ?9,
             status_history_json = ?10, resolution_json = ?11
         WHERE inquiry_id = ?1",
        params![
            inquiry.inquiry_id,
            inquiry.text,
            inquiry.refined_text,
            inquiry.mode.as_str(),
            inquiry.status.as_str(),
            inquiry.parent_id,
            serde_json::to_string(&inquiry.anchors)?,
            serde_json::to_string(&inquiry.mode_history)?,
            at,
            serde_json::to_string(&inquiry.status_history)?,
            inquiry
                .resolution
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
        ],
    )?;
    Ok(())
}

/// The user marks an inquiry understood. Needs at least one of the user's
/// own (not withdrawn) receipts self-assessed `understood`; the agent's
/// explanations never count. The summary is optional.
pub(crate) fn resolve_inquiry(
    connection: &mut Connection,
    inquiry_id: &str,
    summary: Option<&str>,
    at: &str,
) -> Result<Inquiry, SqliteStoreError> {
    let summary = clean_optional(summary, "summary")?;
    let tx = connection.transaction()?;
    let mut inquiry = get_inquiry(&tx, inquiry_id)?
        .ok_or_else(|| invariant(format!("inquiry {inquiry_id} does not exist")))?;
    if inquiry.status == InquiryStatus::Answered {
        return Err(invariant("the inquiry is already marked answered"));
    }
    let mut receipt_ids = crate::inquiry_receipts::understood_receipt_ids(&tx, inquiry_id)?;
    if receipt_ids.is_empty() {
        receipt_ids =
            crate::inquiry_receipts::answered_children_understood_receipt_ids(&tx, inquiry_id)?;
    }
    if receipt_ids.is_empty() {
        return Err(invariant(
            "marking an inquiry answered needs at least one of your own receipts self-assessed as understood (or an answered sub-inquiry)",
        ));
    }
    inquiry.status = InquiryStatus::Answered;
    inquiry.status_history.push(InquiryStatusChange {
        status: InquiryStatus::Answered,
        at: at.to_owned(),
        summary: summary.clone(),
    });
    inquiry.resolution = Some(InquiryResolution {
        summary,
        receipt_ids,
        at: at.to_owned(),
    });
    write_inquiry(&tx, &inquiry, at)?;
    inquiry.updated_at = at.to_owned();
    tx.commit()?;
    Ok(inquiry)
}

pub(crate) fn create_inquiry(
    connection: &mut Connection,
    inquiry_id: &str,
    input: &NewInquiry,
    created_by: &str,
    at: &str,
) -> Result<Inquiry, SqliteStoreError> {
    let text = clean_text(&input.text, "text")?;
    let refined = clean_optional(input.refined_text.as_deref(), "refined_text")?;
    check_anchors(&input.anchors)?;
    let tx = connection.transaction()?;
    check_parent(&tx, inquiry_id, input.parent_id.as_deref())?;
    let history = vec![InquiryModeChange {
        mode: input.mode,
        at: at.to_owned(),
    }];
    let status_history = vec![InquiryStatusChange {
        status: InquiryStatus::Open,
        at: at.to_owned(),
        summary: None,
    }];
    tx.execute(
        "INSERT INTO inquiries(inquiry_id, text, refined_text, mode, status, parent_id,
             anchors_json, mode_history_json, created_by, created_at, updated_at,
             status_history_json)
         VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
        params![
            inquiry_id,
            text,
            refined,
            input.mode.as_str(),
            input.parent_id,
            serde_json::to_string(&input.anchors)?,
            serde_json::to_string(&history)?,
            created_by,
            at,
            serde_json::to_string(&status_history)?,
        ],
    )?;
    let created = get_inquiry(&tx, inquiry_id)?.ok_or_else(|| invariant("inquiry vanished"))?;
    tx.commit()?;
    Ok(created)
}

pub(crate) fn update_inquiry(
    connection: &mut Connection,
    update: &InquiryUpdate,
    at: &str,
) -> Result<Inquiry, SqliteStoreError> {
    let tx = connection.transaction()?;
    let mut inquiry = get_inquiry(&tx, &update.inquiry_id)?
        .ok_or_else(|| invariant(format!("inquiry {} does not exist", update.inquiry_id)))?;
    if let Some(text) = &update.text {
        inquiry.text = clean_text(text, "text")?;
    }
    if let Some(refined) = &update.refined_text {
        inquiry.refined_text = clean_optional(refined.as_deref(), "refined_text")?;
    }
    if let Some(mode) = update.mode
        && mode != inquiry.mode
    {
        inquiry.mode = mode;
        inquiry.mode_history.push(InquiryModeChange {
            mode,
            at: at.to_owned(),
        });
    }
    if let Some(status) = update.status
        && status != inquiry.status
    {
        refuse_answered(status)?;
        // Reopening keeps the receipts; the old resolution stays in the history.
        inquiry.status = status;
        inquiry.resolution = None;
        inquiry.status_history.push(InquiryStatusChange {
            status,
            at: at.to_owned(),
            summary: None,
        });
    }
    if let Some(parent) = &update.parent_id {
        check_parent(&tx, &inquiry.inquiry_id, parent.as_deref())?;
        inquiry.parent_id = parent.clone();
    }
    if let Some(anchors) = &update.anchors {
        check_anchors(anchors)?;
        inquiry.anchors = anchors.clone();
    }
    write_inquiry(&tx, &inquiry, at)?;
    inquiry.updated_at = at.to_owned();
    tx.commit()?;
    Ok(inquiry)
}

pub(crate) fn list_inquiry_links(
    connection: &Connection,
) -> Result<Vec<InquiryLink>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!(
        "{SELECT_LINK} ORDER BY recorded_at ASC, link_id ASC"
    ))?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    rows.map(|row| {
        let (link_id, change_set_id, investigation_id, inquiry_id, origin, note, at, by) = row?;
        Ok(InquiryLink {
            link_id,
            change_set_id,
            investigation_id,
            inquiry_id,
            origin: match origin.as_str() {
                "proposal" => InquiryLinkOrigin::Proposal,
                "user" => InquiryLinkOrigin::User,
                other => {
                    return Err(SqliteStoreError::InvalidStoredValue {
                        field: "inquiry_links.origin",
                        value: other.to_owned(),
                    });
                }
            },
            note,
            recorded_at: at,
            recorded_by: by,
        })
    })
    .collect()
}

/// Replaces the `proposal` links of a change set with what its newest
/// version serves, inside the transaction that stores that version. Ids of
/// inquiries that do not exist are skipped (the version is blocked by the
/// validator in that case); an exploration leaves one record with a short
/// note taken from the rationale.
pub(crate) fn record_proposal_serves(
    tx: &Transaction<'_>,
    change_set_id: &str,
    investigation_id: &str,
    proposal: &Value,
    recorded_by: &str,
    at: &str,
) -> Result<(), SqliteStoreError> {
    tx.execute(
        "DELETE FROM inquiry_links WHERE change_set_id = ?1 AND origin = 'proposal'",
        [change_set_id],
    )?;
    let insert = |inquiry_id: Option<&str>, note: Option<&str>| -> Result<(), SqliteStoreError> {
        tx.execute(
            "INSERT INTO inquiry_links(link_id, change_set_id, investigation_id, inquiry_id,
                 origin, note, recorded_at, recorded_by)
             SELECT ?1, ?2, ?3, ?4, 'proposal', ?5, ?6, ?7
             WHERE ?4 IS NULL OR EXISTS (SELECT 1 FROM inquiries WHERE inquiry_id = ?4)",
            params![
                link_id(change_set_id, inquiry_id, InquiryLinkOrigin::Proposal),
                change_set_id,
                investigation_id,
                inquiry_id,
                note,
                at,
                recorded_by,
            ],
        )?;
        Ok(())
    };
    match ProposalServes::of_proposal(proposal) {
        ProposalServes::Inquiries(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            for id in ids.iter().filter(|id| seen.insert(id.as_str())) {
                insert(Some(id), None)?;
            }
        }
        ProposalServes::Exploration => {
            let note: String = proposal["rationale"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(EXPLORATION_NOTE_CHARS)
                .collect();
            insert(None, Some(note.as_str()).filter(|n| !n.is_empty()))?;
        }
    }
    Ok(())
}

/// The user attaches a change set (typically an exploration) to an inquiry.
pub(crate) fn attach_change_set(
    connection: &mut Connection,
    change_set_id: &str,
    inquiry_id: &str,
    recorded_by: &str,
    at: &str,
) -> Result<InquiryLink, SqliteStoreError> {
    let tx = connection.transaction()?;
    let investigation_id: String = tx
        .query_row(
            "SELECT investigation_id FROM proposed_change_sets WHERE change_set_id = ?1",
            [change_set_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| invariant(format!("change set {change_set_id} does not exist")))?;
    if get_inquiry(&tx, inquiry_id)?.is_none() {
        return Err(invariant(format!("inquiry {inquiry_id} does not exist")));
    }
    let link = InquiryLink {
        link_id: link_id(change_set_id, Some(inquiry_id), InquiryLinkOrigin::User),
        change_set_id: change_set_id.to_owned(),
        investigation_id,
        inquiry_id: Some(inquiry_id.to_owned()),
        origin: InquiryLinkOrigin::User,
        note: None,
        recorded_at: at.to_owned(),
        recorded_by: recorded_by.to_owned(),
    };
    tx.execute(
        "INSERT INTO inquiry_links(link_id, change_set_id, investigation_id, inquiry_id,
             origin, note, recorded_at, recorded_by)
         VALUES (?1, ?2, ?3, ?4, 'user', NULL, ?5, ?6)
         ON CONFLICT(link_id) DO NOTHING",
        params![
            link.link_id,
            link.change_set_id,
            link.investigation_id,
            link.inquiry_id,
            link.recorded_at,
            link.recorded_by,
        ],
    )?;
    tx.commit()?;
    Ok(link)
}

/// Removes a user attachment (proposal links follow the proposal itself).
pub(crate) fn detach_change_set(
    connection: &Connection,
    change_set_id: &str,
    inquiry_id: &str,
) -> Result<bool, SqliteStoreError> {
    Ok(connection.execute(
        "DELETE FROM inquiry_links
         WHERE change_set_id = ?1 AND inquiry_id = ?2 AND origin = 'user'",
        [change_set_id, inquiry_id],
    )? > 0)
}
