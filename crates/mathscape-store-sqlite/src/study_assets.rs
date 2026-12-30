//! Batch 4A study assets & multi-host attachments (`study_assets`,
//! `study_asset_links`, `study_asset_writes`).
//!
//! Study assets represent Xiao-Pi's intuitive explanations (`dialogue_excerpt`)
//! and persisted interactive visualizers (`sketch`, `math_scene`). They are
//! strictly learner-layer reference scaffolds (`pi_scaffold`): they never touch
//! `map_objects`, never raise `Trust`, and remain strictly separate from the
//! learner's own deduction receipts (R6b).

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SqliteStoreError;

pub const STUDY_ASSET_ID_PREFIX: &str = "mathscape:study-asset/";
pub const STUDY_ASSET_LINK_ID_PREFIX: &str = "mathscape:study-asset-link/";
pub const EPISTEMIC_ROLE_PI_SCAFFOLD: &str = "pi_scaffold";
pub const MAX_TITLE_CHARS: usize = 120;
pub const MAX_SUMMARY_CHARS: usize = 280;
pub const MAX_MARKDOWN_BYTES: usize = 64 * 1024;
pub const MAX_READER_NOTE_CHARS: usize = 2_000;
pub const MAX_STROKE_IDS: usize = 2_000;
pub const MIN_CANVAS_CARD_WIDTH: f64 = 180.0;
pub const MAX_CANVAS_CARD_WIDTH: f64 = 720.0;
pub const MIN_CANVAS_CARD_HEIGHT: f64 = 28.0;
pub const MAX_CANVAS_CARD_HEIGHT: f64 = 2_400.0;
pub const MAX_CANVAS_CARD_COORD: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyAssetKind {
    DialogueExcerpt,
    Sketch,
    MathScene,
}

impl StudyAssetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DialogueExcerpt => "dialogue_excerpt",
            Self::Sketch => "sketch",
            Self::MathScene => "math_scene",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "dialogue_excerpt" => Ok(Self::DialogueExcerpt),
            "sketch" => Ok(Self::Sketch),
            "math_scene" => Ok(Self::MathScene),
            _ => Err(SqliteStoreError::InvalidStoredValue {
                field: "study_assets.kind",
                value: raw.to_owned(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyAssetHostKind {
    InkNote,
    MapObject,
    Inquiry,
}

impl StudyAssetHostKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InkNote => "ink_note",
            Self::MapObject => "map_object",
            Self::Inquiry => "inquiry",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "ink_note" => Ok(Self::InkNote),
            "map_object" => Ok(Self::MapObject),
            "inquiry" => Ok(Self::Inquiry),
            _ => Err(SqliteStoreError::InvalidStoredValue {
                field: "study_asset_links.host_kind",
                value: raw.to_owned(),
            }),
        }
    }
}

/// Exact dialogue origin coordinates (§3 location convention).
/// Never stores DOM selection ranges; `byte_start..byte_end` is a left-closed,
/// right-open UTF-8 byte slice into the original assistant reply Markdown.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetDialogueSource {
    pub session_id: String,
    pub thread_id: String,
    pub round_id: String,
    pub speaker: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_start: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_end: Option<u64>,
}

/// World-coordinate bounding box on an Ink page (supports infinite canvas negative coords).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetWorldBbox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

/// Batch 4B pinned canvas reference card placement (world coordinates under the ink layer).
/// Supports infinite canvas negative coordinates; never converts text/LaTeX into fake strokes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetCanvasCard {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default)]
    pub collapsed: bool,
}

/// Optional host-specific anchor payload stored in `study_asset_links.host_anchor_json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetHostAnchor {
    /// For `ink_note`: target page ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    /// For `ink_note`: document head sequence when strokes were captured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_head_seq: Option<u64>,
    /// For `ink_note`: optional selected stroke IDs at attach time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stroke_ids: Vec<String>,
    /// For `ink_note`: optional world-coordinate bounding box of the selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<StudyAssetWorldBbox>,
    /// For `ink_note`: optional Batch 4B pinned reference sticker placement on the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_card: Option<StudyAssetCanvasCard>,
    /// For `map_object`: accepted object revision observed at attach time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_revision: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetRecord {
    pub asset_id: String,
    pub kind: StudyAssetKind,
    pub title: String,
    pub summary: String,
    pub author_attribution: String,
    pub epistemic_role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_copy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_ref_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_source: Option<StudyAssetDialogueSource>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetLinkRecord {
    pub link_id: String,
    pub asset_id: String,
    pub host_kind: StudyAssetHostKind,
    pub host_id: String,
    pub reader_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_anchor: Option<StudyAssetHostAnchor>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetWithLink {
    pub asset: StudyAssetRecord,
    pub link: StudyAssetLinkRecord,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetLibraryEntry {
    pub asset: StudyAssetRecord,
    pub active_link_count: u64,
    pub hosts: Vec<StudyAssetLinkRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetAttachTarget {
    pub host_kind: StudyAssetHostKind,
    pub host_id: String,
    #[serde(default)]
    pub reader_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_anchor: Option<StudyAssetHostAnchor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateStudyAssetRequest {
    pub request_id: String,
    pub kind: StudyAssetKind,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub author_attribution: String,
    #[serde(default)]
    pub markdown_copy: Option<String>,
    #[serde(default)]
    pub external_ref_id: Option<String>,
    #[serde(default)]
    pub dialogue_source: Option<StudyAssetDialogueSource>,
    #[serde(default)]
    pub targets: Vec<StudyAssetAttachTarget>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttachExistingStudyAssetRequest {
    pub request_id: String,
    pub asset_id: String,
    pub target: StudyAssetAttachTarget,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateStudyAssetLinkRequest {
    pub link_id: String,
    pub reader_note: String,
    #[serde(default)]
    pub title: Option<String>,
}

/// Pin, move, resize, collapse, or unpin (`canvas_card = None`) a Batch 4B reference
/// sticker on an existing `ink_note` study-asset link without touching `InkLabOperation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetStudyAssetCanvasCardRequest {
    pub link_id: String,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub canvas_card: Option<StudyAssetCanvasCard>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetMutationReceipt {
    pub request_id: String,
    pub asset: StudyAssetRecord,
    pub links: Vec<StudyAssetLinkRecord>,
    pub created_asset: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetUnlinkReceipt {
    pub request_id: String,
    pub link_id: String,
    pub asset_id: String,
    pub remaining_active_links: u64,
    pub replayed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyAssetDeleteReceipt {
    pub request_id: String,
    pub asset_id: String,
    pub removed_links: u64,
    pub replayed: bool,
}

pub(crate) fn validate_schema(connection: &Connection) -> Result<(), SqliteStoreError> {
    connection.prepare(
        "SELECT asset_id, kind, title, summary, author_attribution, epistemic_role,
                markdown_copy, external_ref_id, source_session_id, source_thread_id,
                source_round_id, source_speaker, source_content_hash,
                source_byte_start, source_byte_end, created_at, updated_at, deleted_at
           FROM study_assets LIMIT 0",
    )?;
    connection.prepare(
        "SELECT link_id, asset_id, host_kind, host_id, reader_note, host_anchor_json,
                created_at, updated_at, removed_at
           FROM study_asset_links LIMIT 0",
    )?;
    connection.prepare(
        "SELECT request_id, operation, result_json, created_at
           FROM study_asset_writes LIMIT 0",
    )?;
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn invariant(message: impl Into<String>) -> SqliteStoreError {
    SqliteStoreError::InkInvariant(message.into())
}

fn clean_single_line(raw: &str, max_chars: usize) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect()
}

fn clean_multiline(raw: &str, max_chars: usize) -> String {
    raw.trim().chars().take(max_chars).collect()
}

fn derive_summary(title: &str, markdown: Option<&str>, provided: &str) -> String {
    let trimmed = clean_single_line(provided, MAX_SUMMARY_CHARS);
    if !trimmed.is_empty() {
        return trimmed;
    }
    if let Some(md) = markdown {
        let compact = clean_single_line(md, MAX_SUMMARY_CHARS);
        if !compact.is_empty() {
            return compact;
        }
    }
    clean_single_line(title, MAX_SUMMARY_CHARS)
}

fn deterministic_id(prefix: &str, seed: &str, salt: i64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix.as_bytes());
    hasher.update([0]);
    hasher.update(seed.as_bytes());
    hasher.update([0]);
    hasher.update(salt.to_le_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    format!("{prefix}{hex}")
}

fn validate_request_id(request_id: &str) -> Result<&str, SqliteStoreError> {
    let trimmed = request_id.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return Err(invariant("study_asset_invalid_request_id"));
    }
    Ok(trimmed)
}

fn validate_canvas_card(
    card: &StudyAssetCanvasCard,
) -> Result<StudyAssetCanvasCard, SqliteStoreError> {
    if !card.x.is_finite()
        || !card.y.is_finite()
        || !card.width.is_finite()
        || card.x.abs() > MAX_CANVAS_CARD_COORD
        || card.y.abs() > MAX_CANVAS_CARD_COORD
    {
        return Err(invariant("study_asset_invalid_canvas_card"));
    }
    let width = card
        .width
        .clamp(MIN_CANVAS_CARD_WIDTH, MAX_CANVAS_CARD_WIDTH);
    let height = match card.height {
        Some(h) if h.is_finite() => Some(h.clamp(MIN_CANVAS_CARD_HEIGHT, MAX_CANVAS_CARD_HEIGHT)),
        Some(_) => return Err(invariant("study_asset_invalid_canvas_card")),
        None => None,
    };
    Ok(StudyAssetCanvasCard {
        x: card.x,
        y: card.y,
        width,
        height,
        collapsed: card.collapsed,
    })
}

fn validate_anchor(
    host_kind: StudyAssetHostKind,
    anchor: Option<&StudyAssetHostAnchor>,
) -> Result<Option<StudyAssetHostAnchor>, SqliteStoreError> {
    let Some(raw) = anchor else {
        return Ok(None);
    };
    let mut normalized = StudyAssetHostAnchor::default();
    match host_kind {
        StudyAssetHostKind::InkNote => {
            if let Some(page_id) = raw
                .page_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                normalized.page_id = Some(page_id.to_owned());
            }
            normalized.captured_head_seq = raw.captured_head_seq;
            if raw.stroke_ids.len() > MAX_STROKE_IDS {
                return Err(invariant("study_asset_too_many_strokes"));
            }
            let mut seen = std::collections::BTreeSet::new();
            for id in &raw.stroke_ids {
                let s = id.trim();
                if !s.is_empty() && seen.insert(s.to_owned()) {
                    normalized.stroke_ids.push(s.to_owned());
                }
            }
            if let Some(bbox) = &raw.bbox {
                if !bbox.min_x.is_finite()
                    || !bbox.min_y.is_finite()
                    || !bbox.max_x.is_finite()
                    || !bbox.max_y.is_finite()
                {
                    return Err(invariant("study_asset_invalid_bbox"));
                }
                normalized.bbox = Some(bbox.clone());
            }
            if let Some(card) = &raw.canvas_card {
                normalized.canvas_card = Some(validate_canvas_card(card)?);
            }
        }
        StudyAssetHostKind::MapObject => {
            if let Some(rev) = raw
                .object_revision
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                normalized.object_revision = Some(rev.to_owned());
            }
        }
        StudyAssetHostKind::Inquiry => {}
    }
    if normalized == StudyAssetHostAnchor::default() {
        Ok(None)
    } else {
        Ok(Some(normalized))
    }
}

fn read_asset_row(row: &rusqlite::Row<'_>) -> Result<StudyAssetRecord, rusqlite::Error> {
    let kind_raw: String = row.get(1)?;
    let kind = StudyAssetKind::parse(&kind_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let source_session_id: Option<String> = row.get(8)?;
    let source_thread_id: Option<String> = row.get(9)?;
    let source_round_id: Option<String> = row.get(10)?;
    let source_speaker: Option<String> = row.get(11)?;
    let source_content_hash: Option<String> = row.get(12)?;
    let source_byte_start: Option<i64> = row.get(13)?;
    let source_byte_end: Option<i64> = row.get(14)?;

    let dialogue_source = match (source_session_id, source_thread_id, source_round_id) {
        (Some(session_id), Some(thread_id), Some(round_id)) => Some(StudyAssetDialogueSource {
            session_id,
            thread_id,
            round_id,
            speaker: source_speaker.unwrap_or_else(|| "agent".to_owned()),
            content_hash: source_content_hash,
            byte_start: source_byte_start.and_then(|v| u64::try_from(v).ok()),
            byte_end: source_byte_end.and_then(|v| u64::try_from(v).ok()),
        }),
        _ => None,
    };

    Ok(StudyAssetRecord {
        asset_id: row.get(0)?,
        kind,
        title: row.get(2)?,
        summary: row.get(3)?,
        author_attribution: row.get(4)?,
        epistemic_role: row.get(5)?,
        markdown_copy: row.get(6)?,
        external_ref_id: row.get(7)?,
        dialogue_source,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        deleted_at: row.get(17)?,
    })
}

fn read_link_row(row: &rusqlite::Row<'_>) -> Result<StudyAssetLinkRecord, rusqlite::Error> {
    let host_kind_raw: String = row.get(2)?;
    let host_kind = StudyAssetHostKind::parse(&host_kind_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let anchor_json: Option<String> = row.get(5)?;
    let host_anchor = match anchor_json {
        Some(raw) => Some(
            serde_json::from_str::<StudyAssetHostAnchor>(&raw).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    5,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
        ),
        None => None,
    };
    Ok(StudyAssetLinkRecord {
        link_id: row.get(0)?,
        asset_id: row.get(1)?,
        host_kind,
        host_id: row.get(3)?,
        reader_note: row.get(4)?,
        host_anchor,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        removed_at: row.get(8)?,
    })
}

fn load_asset_by_id(
    connection: &Connection,
    asset_id: &str,
) -> Result<Option<StudyAssetRecord>, SqliteStoreError> {
    connection
        .query_row(
            "SELECT asset_id, kind, title, summary, author_attribution, epistemic_role,
                    markdown_copy, external_ref_id, source_session_id, source_thread_id,
                    source_round_id, source_speaker, source_content_hash,
                    source_byte_start, source_byte_end, created_at, updated_at, deleted_at
               FROM study_assets
              WHERE asset_id = ?1",
            params![asset_id],
            read_asset_row,
        )
        .optional()
        .map_err(Into::into)
}

fn load_active_asset_by_external_ref(
    connection: &Connection,
    kind: StudyAssetKind,
    external_ref_id: &str,
) -> Result<Option<StudyAssetRecord>, SqliteStoreError> {
    connection
        .query_row(
            "SELECT asset_id, kind, title, summary, author_attribution, epistemic_role,
                    markdown_copy, external_ref_id, source_session_id, source_thread_id,
                    source_round_id, source_speaker, source_content_hash,
                    source_byte_start, source_byte_end, created_at, updated_at, deleted_at
               FROM study_assets
              WHERE kind = ?1 AND external_ref_id = ?2 AND deleted_at IS NULL",
            params![kind.as_str(), external_ref_id],
            read_asset_row,
        )
        .optional()
        .map_err(Into::into)
}

fn load_link_by_id(
    connection: &Connection,
    link_id: &str,
) -> Result<Option<StudyAssetLinkRecord>, SqliteStoreError> {
    connection
        .query_row(
            "SELECT link_id, asset_id, host_kind, host_id, reader_note, host_anchor_json,
                    created_at, updated_at, removed_at
               FROM study_asset_links
              WHERE link_id = ?1",
            params![link_id],
            read_link_row,
        )
        .optional()
        .map_err(Into::into)
}

fn upsert_link_in_tx(
    tx: &rusqlite::Transaction<'_>,
    asset_id: &str,
    target: &StudyAssetAttachTarget,
    now: i64,
    salt_index: usize,
) -> Result<StudyAssetLinkRecord, SqliteStoreError> {
    let host_id = target.host_id.trim();
    if host_id.is_empty() || host_id.len() > 256 {
        return Err(invariant("study_asset_invalid_host_id"));
    }
    let reader_note = clean_multiline(&target.reader_note, MAX_READER_NOTE_CHARS);
    let anchor = validate_anchor(target.host_kind, target.host_anchor.as_ref())?;
    let target_page = anchor.as_ref().and_then(|a| a.page_id.as_deref());

    // Prevent duplicate active attachment for the same (asset, host_kind, host_id, page_id).
    let existing_links: Vec<StudyAssetLinkRecord> = {
        let mut stmt = tx.prepare(
            "SELECT link_id, asset_id, host_kind, host_id, reader_note, host_anchor_json,
                    created_at, updated_at, removed_at
               FROM study_asset_links
              WHERE asset_id = ?1 AND host_kind = ?2 AND host_id = ?3 AND removed_at IS NULL
              ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(
            params![asset_id, target.host_kind.as_str(), host_id],
            read_link_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    if let Some(existing) = existing_links.into_iter().find(|link| {
        if target.host_kind == StudyAssetHostKind::InkNote {
            link.host_anchor.as_ref().and_then(|a| a.page_id.as_deref()) == target_page
        } else {
            true
        }
    }) {
        let next_note = if !reader_note.is_empty() {
            reader_note
        } else {
            existing.reader_note.clone()
        };
        let next_anchor = match (anchor, existing.host_anchor.clone()) {
            (Some(mut incoming), Some(prev)) => {
                if incoming.canvas_card.is_none() {
                    incoming.canvas_card = prev.canvas_card;
                }
                Some(incoming)
            }
            (Some(incoming), None) => Some(incoming),
            (None, prev) => prev,
        };
        let anchor_json = next_anchor
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        tx.execute(
            "UPDATE study_asset_links
                SET reader_note = ?2, host_anchor_json = ?3, updated_at = ?4
              WHERE link_id = ?1",
            params![existing.link_id, next_note, anchor_json, now],
        )?;
        return Ok(StudyAssetLinkRecord {
            reader_note: next_note,
            host_anchor: next_anchor,
            updated_at: now,
            ..existing
        });
    }

    let anchor_json = anchor.as_ref().map(serde_json::to_string).transpose()?;
    let seed = format!(
        "{asset_id}|{}|{host_id}|{}|{salt_index}",
        target.host_kind.as_str(),
        target_page.unwrap_or("")
    );
    let link_id = deterministic_id(STUDY_ASSET_LINK_ID_PREFIX, &seed, now);
    tx.execute(
        "INSERT INTO study_asset_links(
            link_id, asset_id, host_kind, host_id, reader_note, host_anchor_json,
            created_at, updated_at, removed_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, NULL)",
        params![
            link_id,
            asset_id,
            target.host_kind.as_str(),
            host_id,
            reader_note,
            anchor_json,
            now,
        ],
    )?;
    Ok(StudyAssetLinkRecord {
        link_id,
        asset_id: asset_id.to_owned(),
        host_kind: target.host_kind,
        host_id: host_id.to_owned(),
        reader_note,
        host_anchor: anchor,
        created_at: now,
        updated_at: now,
        removed_at: None,
    })
}

pub fn create_and_attach_study_asset(
    connection: &mut Connection,
    request: &CreateStudyAssetRequest,
) -> Result<StudyAssetMutationReceipt, SqliteStoreError> {
    let request_id = validate_request_id(&request.request_id)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

    if let Some(cached) = tx
        .query_row(
            "SELECT result_json FROM study_asset_writes WHERE request_id = ?1",
            params![request_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut receipt: StudyAssetMutationReceipt = serde_json::from_str(&cached)?;
        receipt.replayed = true;
        return Ok(receipt);
    }

    let now = now_ms();
    let title = clean_single_line(&request.title, MAX_TITLE_CHARS);
    if title.is_empty() {
        return Err(invariant("study_asset_empty_title"));
    }
    let author = clean_single_line(&request.author_attribution, 64);
    let author_attribution = if author.is_empty() {
        "小π".to_owned()
    } else {
        author
    };

    let (markdown_copy, external_ref_id) = match request.kind {
        StudyAssetKind::DialogueExcerpt => {
            let md = request
                .markdown_copy
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invariant("study_asset_empty_excerpt"))?;
            if md.len() > MAX_MARKDOWN_BYTES {
                return Err(invariant("study_asset_excerpt_too_large"));
            }
            (Some(md.to_owned()), None)
        }
        StudyAssetKind::Sketch | StudyAssetKind::MathScene => {
            let ext = request
                .external_ref_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invariant("study_asset_missing_external_ref"))?;
            let md = request
                .markdown_copy
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(2_000).collect::<String>());
            (md, Some(ext.to_owned()))
        }
    };

    if let Some(src) = &request.dialogue_source
        && let (Some(start), Some(end)) = (src.byte_start, src.byte_end)
        && end < start
    {
        return Err(invariant("study_asset_invalid_byte_range"));
    }

    let summary = derive_summary(&title, markdown_copy.as_deref(), &request.summary);

    let (asset, created_asset) = if let Some(ext) = external_ref_id.as_deref()
        && let Some(existing) = load_active_asset_by_external_ref(&tx, request.kind, ext)?
    {
        (existing, false)
    } else {
        let seed = format!(
            "{request_id}|{}|{title}|{}",
            request.kind.as_str(),
            external_ref_id.as_deref().unwrap_or("")
        );
        let asset_id = deterministic_id(STUDY_ASSET_ID_PREFIX, &seed, now);
        let src = request.dialogue_source.as_ref();
        let byte_start = src
            .and_then(|s| s.byte_start)
            .map(|v| {
                i64::try_from(v).map_err(|_| SqliteStoreError::IntegerRange {
                    field: "study_assets.source_byte_start",
                    value: v,
                })
            })
            .transpose()?;
        let byte_end = src
            .and_then(|s| s.byte_end)
            .map(|v| {
                i64::try_from(v).map_err(|_| SqliteStoreError::IntegerRange {
                    field: "study_assets.source_byte_end",
                    value: v,
                })
            })
            .transpose()?;

        tx.execute(
            "INSERT INTO study_assets(
                asset_id, kind, title, summary, author_attribution, epistemic_role,
                markdown_copy, external_ref_id,
                source_session_id, source_thread_id, source_round_id, source_speaker,
                source_content_hash, source_byte_start, source_byte_end,
                created_at, updated_at, deleted_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8,
                ?9, ?10, ?11, ?12,
                ?13, ?14, ?15,
                ?16, ?16, NULL
             )",
            params![
                asset_id,
                request.kind.as_str(),
                title,
                summary,
                author_attribution,
                EPISTEMIC_ROLE_PI_SCAFFOLD,
                markdown_copy,
                external_ref_id,
                src.map(|s| s.session_id.trim()),
                src.map(|s| s.thread_id.trim()),
                src.map(|s| s.round_id.trim()),
                src.map(|s| {
                    let sp = s.speaker.trim();
                    if sp.is_empty() { "agent" } else { sp }
                }),
                src.and_then(|s| s.content_hash.as_deref().map(str::trim))
                    .filter(|s| !s.is_empty()),
                byte_start,
                byte_end,
                now,
            ],
        )?;
        let inserted = load_asset_by_id(&tx, &asset_id)?
            .ok_or_else(|| invariant("study_asset_insert_missing"))?;
        (inserted, true)
    };

    let mut links = Vec::with_capacity(request.targets.len());
    for (idx, target) in request.targets.iter().enumerate() {
        links.push(upsert_link_in_tx(&tx, &asset.asset_id, target, now, idx)?);
    }

    let receipt = StudyAssetMutationReceipt {
        request_id: request_id.to_owned(),
        asset,
        links,
        created_asset,
        replayed: false,
    };
    let encoded = serde_json::to_string(&receipt)?;
    tx.execute(
        "INSERT INTO study_asset_writes(request_id, operation, result_json, created_at)
         VALUES (?1, 'create_and_attach', ?2, ?3)",
        params![request_id, encoded, now],
    )?;
    tx.commit()?;
    Ok(receipt)
}

pub fn attach_existing_study_asset(
    connection: &mut Connection,
    request: &AttachExistingStudyAssetRequest,
) -> Result<StudyAssetMutationReceipt, SqliteStoreError> {
    let request_id = validate_request_id(&request.request_id)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

    if let Some(cached) = tx
        .query_row(
            "SELECT result_json FROM study_asset_writes WHERE request_id = ?1",
            params![request_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut receipt: StudyAssetMutationReceipt = serde_json::from_str(&cached)?;
        receipt.replayed = true;
        return Ok(receipt);
    }

    let asset = load_asset_by_id(&tx, request.asset_id.trim())?
        .filter(|a| a.deleted_at.is_none())
        .ok_or_else(|| invariant("study_asset_not_found"))?;
    let now = now_ms();
    let link = upsert_link_in_tx(&tx, &asset.asset_id, &request.target, now, 0)?;
    let receipt = StudyAssetMutationReceipt {
        request_id: request_id.to_owned(),
        asset,
        links: vec![link],
        created_asset: false,
        replayed: false,
    };
    let encoded = serde_json::to_string(&receipt)?;
    tx.execute(
        "INSERT INTO study_asset_writes(request_id, operation, result_json, created_at)
         VALUES (?1, 'attach_existing', ?2, ?3)",
        params![request_id, encoded, now],
    )?;
    tx.commit()?;
    Ok(receipt)
}

pub fn update_study_asset_link(
    connection: &mut Connection,
    request: &UpdateStudyAssetLinkRequest,
) -> Result<StudyAssetWithLink, SqliteStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing = load_link_by_id(&tx, request.link_id.trim())?
        .filter(|link| link.removed_at.is_none())
        .ok_or_else(|| invariant("study_asset_link_not_found"))?;
    let now = now_ms();
    let reader_note = clean_multiline(&request.reader_note, MAX_READER_NOTE_CHARS);
    tx.execute(
        "UPDATE study_asset_links SET reader_note = ?2, updated_at = ?3 WHERE link_id = ?1",
        params![existing.link_id, reader_note, now],
    )?;
    if let Some(raw_title) = request.title.as_deref() {
        let title = clean_single_line(raw_title, MAX_TITLE_CHARS);
        if title.is_empty() {
            return Err(invariant("study_asset_empty_title"));
        }
        tx.execute(
            "UPDATE study_assets SET title = ?2, updated_at = ?3 WHERE asset_id = ?1 AND deleted_at IS NULL",
            params![existing.asset_id, title, now],
        )?;
    }
    let asset = load_asset_by_id(&tx, &existing.asset_id)?
        .filter(|a| a.deleted_at.is_none())
        .ok_or_else(|| invariant("study_asset_not_found"))?;
    let link = load_link_by_id(&tx, &existing.link_id)?
        .ok_or_else(|| invariant("study_asset_link_not_found"))?;
    tx.commit()?;
    Ok(StudyAssetWithLink { asset, link })
}

pub fn set_study_asset_canvas_card(
    connection: &mut Connection,
    request: &SetStudyAssetCanvasCardRequest,
) -> Result<StudyAssetWithLink, SqliteStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing = load_link_by_id(&tx, request.link_id.trim())?
        .filter(|link| link.removed_at.is_none())
        .ok_or_else(|| invariant("study_asset_link_not_found"))?;
    if existing.host_kind != StudyAssetHostKind::InkNote {
        return Err(invariant("study_asset_canvas_card_requires_ink_note"));
    }
    let validated_card = request
        .canvas_card
        .as_ref()
        .map(validate_canvas_card)
        .transpose()?;
    let mut next_anchor = existing.host_anchor.clone().unwrap_or_default();
    if let Some(page_id) = request
        .page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        next_anchor.page_id = Some(page_id.to_owned());
    }
    next_anchor.canvas_card = validated_card;
    let stored_anchor = if next_anchor == StudyAssetHostAnchor::default() {
        None
    } else {
        Some(next_anchor)
    };
    let anchor_json = stored_anchor
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let now = now_ms();
    tx.execute(
        "UPDATE study_asset_links
            SET host_anchor_json = ?2, updated_at = ?3
          WHERE link_id = ?1",
        params![existing.link_id, anchor_json, now],
    )?;
    let asset = load_asset_by_id(&tx, &existing.asset_id)?
        .filter(|a| a.deleted_at.is_none())
        .ok_or_else(|| invariant("study_asset_not_found"))?;
    let link = load_link_by_id(&tx, &existing.link_id)?
        .ok_or_else(|| invariant("study_asset_link_not_found"))?;
    tx.commit()?;
    Ok(StudyAssetWithLink { asset, link })
}

pub fn unlink_study_asset(
    connection: &mut Connection,
    request_id: &str,
    link_id: &str,
) -> Result<StudyAssetUnlinkReceipt, SqliteStoreError> {
    let request_id = validate_request_id(request_id)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

    if let Some(cached) = tx
        .query_row(
            "SELECT result_json FROM study_asset_writes WHERE request_id = ?1",
            params![request_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut receipt: StudyAssetUnlinkReceipt = serde_json::from_str(&cached)?;
        receipt.replayed = true;
        return Ok(receipt);
    }

    let existing = load_link_by_id(&tx, link_id.trim())?
        .ok_or_else(|| invariant("study_asset_link_not_found"))?;
    let now = now_ms();
    if existing.removed_at.is_none() {
        tx.execute(
            "UPDATE study_asset_links SET removed_at = ?2, updated_at = ?2 WHERE link_id = ?1",
            params![existing.link_id, now],
        )?;
    }
    let remaining: i64 = tx.query_row(
        "SELECT COUNT(*) FROM study_asset_links WHERE asset_id = ?1 AND removed_at IS NULL",
        params![existing.asset_id],
        |row| row.get(0),
    )?;
    let receipt = StudyAssetUnlinkReceipt {
        request_id: request_id.to_owned(),
        link_id: existing.link_id,
        asset_id: existing.asset_id,
        remaining_active_links: u64::try_from(remaining).unwrap_or(0),
        replayed: false,
    };
    let encoded = serde_json::to_string(&receipt)?;
    tx.execute(
        "INSERT INTO study_asset_writes(request_id, operation, result_json, created_at)
         VALUES (?1, 'unlink', ?2, ?3)",
        params![request_id, encoded, now],
    )?;
    tx.commit()?;
    Ok(receipt)
}

pub fn delete_study_asset(
    connection: &mut Connection,
    request_id: &str,
    asset_id: &str,
) -> Result<StudyAssetDeleteReceipt, SqliteStoreError> {
    let request_id = validate_request_id(request_id)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

    if let Some(cached) = tx
        .query_row(
            "SELECT result_json FROM study_asset_writes WHERE request_id = ?1",
            params![request_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let mut receipt: StudyAssetDeleteReceipt = serde_json::from_str(&cached)?;
        receipt.replayed = true;
        return Ok(receipt);
    }

    let asset = load_asset_by_id(&tx, asset_id.trim())?
        .ok_or_else(|| invariant("study_asset_not_found"))?;
    let now = now_ms();
    let removed = tx.execute(
        "UPDATE study_asset_links
            SET removed_at = ?2, updated_at = ?2
          WHERE asset_id = ?1 AND removed_at IS NULL",
        params![asset.asset_id, now],
    )?;
    if asset.deleted_at.is_none() {
        tx.execute(
            "UPDATE study_assets SET deleted_at = ?2, updated_at = ?2 WHERE asset_id = ?1",
            params![asset.asset_id, now],
        )?;
    }
    let receipt = StudyAssetDeleteReceipt {
        request_id: request_id.to_owned(),
        asset_id: asset.asset_id,
        removed_links: removed as u64,
        replayed: false,
    };
    let encoded = serde_json::to_string(&receipt)?;
    tx.execute(
        "INSERT INTO study_asset_writes(request_id, operation, result_json, created_at)
         VALUES (?1, 'delete_asset', ?2, ?3)",
        params![request_id, encoded, now],
    )?;
    tx.commit()?;
    Ok(receipt)
}

pub fn list_study_assets_for_host(
    connection: &Connection,
    host_kind: StudyAssetHostKind,
    host_id: &str,
) -> Result<Vec<StudyAssetWithLink>, SqliteStoreError> {
    let mut stmt = connection.prepare(
        "SELECT l.link_id, l.asset_id, l.host_kind, l.host_id, l.reader_note, l.host_anchor_json,
                l.created_at, l.updated_at, l.removed_at,
                a.asset_id, a.kind, a.title, a.summary, a.author_attribution, a.epistemic_role,
                a.markdown_copy, a.external_ref_id, a.source_session_id, a.source_thread_id,
                a.source_round_id, a.source_speaker, a.source_content_hash,
                a.source_byte_start, a.source_byte_end, a.created_at, a.updated_at, a.deleted_at
           FROM study_asset_links l
           JOIN study_assets a ON a.asset_id = l.asset_id
          WHERE l.host_kind = ?1
            AND l.host_id = ?2
            AND l.removed_at IS NULL
            AND a.deleted_at IS NULL
          ORDER BY l.created_at DESC",
    )?;
    let rows = stmt.query_map(params![host_kind.as_str(), host_id.trim()], |row| {
        let link = read_link_row(row)?;
        let kind_raw: String = row.get(10)?;
        let kind = StudyAssetKind::parse(&kind_raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, Box::new(e))
        })?;
        let source_session_id: Option<String> = row.get(17)?;
        let source_thread_id: Option<String> = row.get(18)?;
        let source_round_id: Option<String> = row.get(19)?;
        let source_speaker: Option<String> = row.get(20)?;
        let source_content_hash: Option<String> = row.get(21)?;
        let source_byte_start: Option<i64> = row.get(22)?;
        let source_byte_end: Option<i64> = row.get(23)?;
        let dialogue_source = match (source_session_id, source_thread_id, source_round_id) {
            (Some(session_id), Some(thread_id), Some(round_id)) => Some(StudyAssetDialogueSource {
                session_id,
                thread_id,
                round_id,
                speaker: source_speaker.unwrap_or_else(|| "agent".to_owned()),
                content_hash: source_content_hash,
                byte_start: source_byte_start.and_then(|v| u64::try_from(v).ok()),
                byte_end: source_byte_end.and_then(|v| u64::try_from(v).ok()),
            }),
            _ => None,
        };
        let asset = StudyAssetRecord {
            asset_id: row.get(9)?,
            kind,
            title: row.get(11)?,
            summary: row.get(12)?,
            author_attribution: row.get(13)?,
            epistemic_role: row.get(14)?,
            markdown_copy: row.get(15)?,
            external_ref_id: row.get(16)?,
            dialogue_source,
            created_at: row.get(24)?,
            updated_at: row.get(25)?,
            deleted_at: row.get(26)?,
        };
        Ok(StudyAssetWithLink { asset, link })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn list_active_study_assets(
    connection: &Connection,
    query: Option<&str>,
    kind_filter: Option<StudyAssetKind>,
) -> Result<Vec<StudyAssetLibraryEntry>, SqliteStoreError> {
    let mut stmt = connection.prepare(
        "SELECT asset_id, kind, title, summary, author_attribution, epistemic_role,
                markdown_copy, external_ref_id, source_session_id, source_thread_id,
                source_round_id, source_speaker, source_content_hash,
                source_byte_start, source_byte_end, created_at, updated_at, deleted_at
           FROM study_assets
          WHERE deleted_at IS NULL
          ORDER BY updated_at DESC, created_at DESC",
    )?;
    let all_assets: Vec<StudyAssetRecord> = stmt
        .query_map([], read_asset_row)?
        .collect::<Result<Vec<_>, _>>()?;

    let needle = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    let mut link_stmt = connection.prepare(
        "SELECT link_id, asset_id, host_kind, host_id, reader_note, host_anchor_json,
                created_at, updated_at, removed_at
           FROM study_asset_links
          WHERE asset_id = ?1 AND removed_at IS NULL
          ORDER BY created_at DESC",
    )?;

    let mut out = Vec::new();
    for asset in all_assets {
        if let Some(filter) = kind_filter
            && asset.kind != filter
        {
            continue;
        }
        let hosts: Vec<StudyAssetLinkRecord> = link_stmt
            .query_map(params![asset.asset_id], read_link_row)?
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(ref q) = needle {
            let haystack = format!(
                "{} {} {} {} {}",
                asset.title.to_lowercase(),
                asset.summary.to_lowercase(),
                asset.markdown_copy.as_deref().unwrap_or("").to_lowercase(),
                asset
                    .external_ref_id
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase(),
                hosts
                    .iter()
                    .map(|h| h.reader_note.to_lowercase())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            if !haystack.contains(q.as_str()) {
                continue;
            }
        }
        let active_link_count = hosts.len() as u64;
        out.push(StudyAssetLibraryEntry {
            asset,
            active_link_count,
            hosts,
        });
    }
    Ok(out)
}
